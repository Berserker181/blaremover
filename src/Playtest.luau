-- The part that runs inside a playtest: it notes errors, and players who appear in the wrong place.
-- It only looks. The checker program carries the news to the plugin in the window where the game is made.

local LocalizationService = game:GetService("LocalizationService")
local LogService = game:GetService("LogService")
local Players = game:GetService("Players")
local RunService = game:GetService("RunService")
local ScriptContext = game:GetService("ScriptContext")

local Cleaner = require("./Cleaner")
local Objects = require("./Objects")
local Paths = require("./Paths")
local Program = require("./Program")

local Playtest = {}

local MOST_EVENTS = 100
local SEND_EVERY = 0.5
-- Roblox places a character on a spawn within a moment. After that, how far is still "at" it?
local SETTLE, NEAR, NEAR_HEIGHT = 0.5, 12, 30
local EARLY = 5
local LONGEST_NOTE = 300
local ROOM = 10
local REMOTE = "ChatRuleCheckerPlaytest"

-- The same name in the playtest and in the window where the game is made.
function Playtest.place(): string
	return tostring(game.PlaceId)
end

-- Turns an error into something to show. Returns nil for errors that aren't from a script in the game.
function Playtest.readError(message: string, trace: string, source: Instance?): any?
	-- "ServerScriptService.Shop:12: attempt to index nil", where the first part can be a module.
	local where, line, note = string.match(message, "^(.-):(%d+): (.*)$")
	if not where then
		where, line = string.match(trace, "^%s*([^\n]-), line (%d+)")
		note = message
	end
	if source and not where then
		where = Paths.of(source)
	end
	local service = string.match(where or "", "^([^.]+)%.")
	if not service or not (pcall(function()
		assert(game:FindFirstChild(service))
	end)) then
		return nil
	end
	return { rule = "test-error", where = where, line = tonumber(line), note = string.sub(note, 1, LONGEST_NOTE) }
end

-- The game's scripts start before the plugins, so their first errors have no listener yet. The output still has them:
-- the error, then "Stack Begin", a line for each place, and "Stack End". Studio keeps the newest 512 lines.
local function readOutput(tell: (string, string) -> ())
	local lines = LogService:GetLogHistory()
	for index, line in lines do
		if line.messageType == Enum.MessageType.MessageError then
			local trace = {}
			if lines[index + 1] and lines[index + 1].message == "Stack Begin" then
				for next = index + 2, #lines do
					local where, number = string.match(lines[next].message, "^Script '(.*)', Line (%d+)")
					if not where then
						break
					end
					table.insert(trace, `{where}, line {number}`)
				end
			end
			tell(line.message, table.concat(trace, "\n"))
		end
	end
end

-- The nearest spawn this player can use, and how far away it is on the ground and in height.
local function nearestSpawn(player: Player, position: Vector3): (any, number, number)
	local best, distance, height = nil, math.huge, 0
	for _, spawn: any in workspace:GetDescendants() do
		if spawn.ClassName == "SpawnLocation" and spawn.Enabled and (spawn.Neutral or (not player.Neutral and spawn.TeamColor == player.TeamColor)) then
			local away = position - spawn.Position
			-- From the edge of the spawn, because some spawns are as large as a room.
			local ground = math.max(0, Vector3.new(away.X, 0, away.Z).Magnitude - math.max(spawn.Size.X, spawn.Size.Z) / 2)
			if ground < distance then
				best, distance, height = spawn, ground, math.abs(away.Y)
			end
		end
	end
	return best, distance, height
end

local function watchCharacter(player: Player, character: Model, tell: (any) -> ())
	local root = character:WaitForChild("HumanoidRootPart", 10) :: any
	local humanoid = character:FindFirstChildOfClass("Humanoid")
	if not root or not humanoid then
		return
	end
	local where = "Workspace"
	task.wait(SETTLE)
	if root.Parent then
		local spawn, distance, height = nearestSpawn(player, root.Position)
		if spawn then
			where = Paths.of(spawn)
			if distance > NEAR or height > NEAR_HEIGHT then
				tell({ rule = "test-far-spawn", where = where, note = `{math.round(math.max(distance, height))} studs away from the nearest spawn` })
			end
		end
	end
	local bottom = Objects.world().bottom
	local started = os.clock()
	while os.clock() - started < EARLY do
		-- The body can be gone from the game, which is what happens far below the map.
		if not root:IsDescendantOf(workspace) or root.Position.Y < bottom or humanoid.Health <= 0 then
			-- Somebody who leaves or gets a new body on purpose didn't fall.
			if player.Parent and player.Character == character then
				tell({ rule = "test-fell", where = where, note = `After {math.floor((os.clock() - started + SETTLE) * 10) / 10} seconds` })
			end
			return
		end
		task.wait(0.2)
	end
end

-- Which of these events are from the playtest that started at this time. Older ones can be left over when nobody
-- fetched them. Studio says a little late that a playtest started, so there is room before it.
function Playtest.since(events: { any }, started: number): { any }
	local new = {}
	for _, event in events do
		if type(event) == "table" and (tonumber(event.at) or started) >= started - ROOM then
			table.insert(new, event)
		end
	end
	return new
end

-- Only the server of a playtest can send requests, so the players' copies of the plugin tell their news to the
-- server's copy. The way there is only in the playtest, never in the game itself.
local function openWay(cleaner: Cleaner.Cleaner, tell: (any) -> ())
	local remote = Instance.new("RemoteEvent")
	remote.Name = REMOTE
	cleaner:listen(remote.OnServerEvent, function(_, events)
		if type(events) ~= "table" then
			return
		end
		for index = 1, math.min(#events, MOST_EVENTS) do
			local event = events[index]
			if type(event) == "table" and event.rule == "test-error" and type(event.where) == "string" and type(event.note) == "string" then
				tell({ rule = "test-error", where = string.sub(event.where, 1, LONGEST_NOTE), line = tonumber(event.line), note = string.sub(event.note, 1, LONGEST_NOTE) })
			end
		end
	end)
	-- Not in a place where a game's scripts look for their own things.
	remote.Parent = LocalizationService
	cleaner:add(function()
		remote:Destroy()
	end)
end

function Playtest.watch(cleaner: Cleaner.Cleaner)
	local place = Playtest.place()
	local waiting: { any } = {}
	local seen: { [string]: boolean } = {}
	local count, running = 0, true
	local function tell(event: any)
		local key = `{event.rule}|{event.where}|{event.line}|{event.note}`
		if event.rule ~= "test-error" then
			-- Once for each spawn is enough.
			key = `{event.rule}|{event.where}`
		end
		if not seen[key] and count < MOST_EVENTS then
			seen[key] = true
			count += 1
			event.at = os.time()
			table.insert(waiting, event)
		end
	end

	local function tellError(message: string, trace: string, source: Instance?)
		local event = Playtest.readError(message, trace, source)
		if event then
			tell(event)
		end
	end
	-- First listen, then look back, so that nothing is missed in between. An error that is in both is told once.
	cleaner:listen(ScriptContext.Error, tellError)
	pcall(readOutput, tellError)
	-- The game's own copy of the players is on the server. Looking at them twice would tell everything twice.
	local isServer = RunService:IsServer()
	if isServer then
		openWay(cleaner, tell)
		local function watchPlayer(player: any)
			cleaner:listen(player.CharacterAdded, function(character)
				watchCharacter(player, character, tell)
			end)
			if player.Character then
				task.spawn(watchCharacter, player, player.Character, tell)
			end
		end
		cleaner:listen(Players.PlayerAdded, watchPlayer)
		for _, player in Players:GetPlayers() do
			watchPlayer(player)
		end
	end
	task.spawn(function()
		while running do
			task.wait(SEND_EVERY)
			if #waiting > 0 then
				local events = waiting
				waiting = {}
				local isTold = pcall(function()
					if isServer then
						Program.report(place, events)
					else
						LocalizationService:WaitForChild(REMOTE, 10):FireServer(events)
					end
				end)
				-- Without the program there is nobody to tell yet, and a playtest is no time to complain about it.
				if not isTold then
					table.move(waiting, 1, #waiting, #events + 1, events)
					waiting = events
				end
			end
		end
	end)
	cleaner:add(function()
		running = false
	end)
end

return Playtest
