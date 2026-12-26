-- Talks to the checker program (sharp-luau), which runs next to Studio on the same computer.
-- It says what it needs and what it answers in sharp-luau/src/server.rs.

local HttpService = game:GetService("HttpService")

local Paths = require("./Paths")

local Program = {}

-- Studio refuses the address written as numbers.
local ADDRESS = "http://localhost:34910"
-- The way of talking. The program knows older ones too, but this plugin only knows this one: opening the program is
-- what installs the plugin, so the program is never the older one for long.
local PROTOCOL = 4
-- Studio refuses requests over 1 MB. Quotes and line ends take twice the space once they're packed.
local LARGEST_REQUEST, USUAL_BATCH = 1_000_000, 400_000
-- What is said about a script or a folder, apart from its text.
local USUAL_ENTRY = 300

Program.NOT_RUNNING = "The checker program isn't running. Open ChatRuleChecker, the program you downloaded, then press Check my game again. If Studio asks whether this plugin may use localhost, allow it: that is your own computer."

-- The program doesn't know this check. It was opened again, or other games needed the room.
Program.RESTARTED = "The checker program was restarted. Check your game again."
-- What the program knows isn't what this plugin thinks it knows, for example because a request came too late.
Program.OUT_OF_STEP = "The plugin and the checker program lost track of each other. Check your game again."
local OLD_PROGRAM = "The checker program is older than this plugin. Open the newest ChatRuleChecker, then press Check my game again."

-- How many seconds went by for requests without a good answer. On Windows, each try can take two.
Program.waited = 0

-- What the program is told about a script, or about something around it. See Tree.
export type Entry = { id: number, name: string, class: string, text: number?, source: string? }
-- Something the plugin noticed by itself. `object` is its place in the session's list of objects.
export type Item = { rule: string, where: string, object: number?, script: number?, line: number?, note: string? }

-- Sends one request. Stops with an error in plain words if there is no good answer.
local function ask(path: string, body: string): any
	local started = os.clock()
	local ok, response = pcall(function()
		return HttpService:RequestAsync({
			Url = ADDRESS .. path,
			Method = "POST",
			Headers = { ["Content-Type"] = "application/json", ["X-Sharp-Luau"] = "1" },
			Body = body,
		})
	end)
	if not ok or not response.Success then
		Program.waited += os.clock() - started
	end
	if not ok then
		local problem = tostring(response)
		error(if string.find(problem, "ConnectFail", 1, true) then Program.NOT_RUNNING else `{Program.NOT_RUNNING} (Studio said: {problem})`, 0)
	end
	local read, answer = pcall(function()
		return HttpService:JSONDecode(response.Body)
	end)
	if not read or type(answer) ~= "table" then
		error("Something else than the checker program answered. Is another program using port 34910?", 0)
	end
	if response.StatusCode == 410 then
		error(Program.RESTARTED, 0)
	elseif response.StatusCode == 409 then
		error(Program.OUT_OF_STEP, 0)
	elseif path == "/start" and response.StatusCode == 400 and not answer.newest then
		-- Programs from before protocol 4 only say that something doesn't fit, not who is old.
		error(OLD_PROGRAM, 0)
	end
	if not response.Success then
		error(tostring(answer.error), 0)
	end
	return answer
end

-- Whether it helps to send everything again.
function Program.isLost(problem: any): boolean
	return problem == Program.RESTARTED or problem == Program.OUT_OF_STEP
end

-- A name that this window makes up for itself. Studio gives none, and a game that isn't published has no number either.
local window = HttpService:GenerateGUID(false)

-- When this process of Studio started, in milliseconds by two clocks. A playtest runs in the same process as the
-- window that started it, so both find the same, and that is the only thing they have in common.
local LOOKS = 5
local function process(): { start: number, clock: number }
	local starts, clocks = {}, {}
	for index = 1, LOOKS do
		-- The three clocks can't be read at the same moment, but the middle one of a few tries is close.
		local clock, elapsed, now = os.clock(), elapsedTime(), DateTime.now().UnixTimestampMillis
		starts[index], clocks[index] = now - elapsed * 1000, (clock - elapsed) * 1000
	end
	table.sort(starts)
	table.sort(clocks)
	return { start = math.round(starts[LOOKS // 2 + 1]), clock = math.round(clocks[LOOKS // 2 + 1]) }
end

function Program.start(): string
	local place = { id = tostring(game.PlaceId), name = Paths.clean(game.Name) }
	return ask("/start", HttpService:JSONEncode({ protocol = PROTOCOL, oldest = PROTOCOL, window = window, process = process(), place = place })).check
end

-- Sends what changed, in as few requests as possible. `revision` is the number of this change.
-- Returns the scripts that are too large to send.
function Program.send(check: string, revision: number, scripts: { Entry }, objects: { Entry }, remove: { number }, progress: ((number) -> ())?): { Entry }
	local refused: { any } = {}
	local function send(name: string, batch: { any })
		local request: any = { check = check, revision = revision, scripts = {} }
		request[name] = batch
		local body = HttpService:JSONEncode(request)
		if #body <= LARGEST_REQUEST then
			ask("/scripts", body)
		elseif #batch == 1 then
			table.insert(refused, batch[1])
		else
			local half = #batch // 2
			send(name, table.move(batch, 1, half, 1, {}))
			send(name, table.move(batch, half + 1, #batch, 1, {}))
		end
	end
	local function sendAll(name: string, all: { any }, told: ((number) -> ())?)
		local batch: { any }, size = {}, 0
		for index, entry in all do
			table.insert(batch, entry)
			size += if type(entry) == "number" then 10 else #(entry.source or "") + USUAL_ENTRY
			if size >= USUAL_BATCH or index == #all then
				send(name, batch)
				batch, size = {}, 0
				if told then
					told(index)
				end
			end
		end
	end
	sendAll("remove", remove)
	sendAll("objects", objects)
	sendAll("scripts", scripts, progress)
	return refused
end

-- Checks what was sent. With `ways`, the answer also has the ways to things in the game that the scripts write: see Ways.
-- `interpreter` is how much the program may work out: "off", "fast", "balanced" or "deep". An older program doesn't know that and leaves it out. `revision` and `count`, the number of scripts, say what the answer has to be about.
function Program.check(check: string, revision: number, count: number, numbers: { string }, items: { Item }, interpreter: string, ways: boolean): { scripts: number, findings: { any }, ways: { any }? }
	local answer = ask("/check", HttpService:JSONEncode({ check = check, revision = revision, count = count, numbers = numbers, items = items, interpreter = interpreter, ways = ways }))
	if answer.check ~= check or answer.revision ~= revision then
		error(Program.OUT_OF_STEP, 0)
	end
	return answer
end

-- Forgets a whole check. The program only has room for a few.
function Program.finish(check: string)
	ask("/finish", HttpService:JSONEncode({ check = check }))
end

-- During a playtest the plugin runs a second time, inside the running game. The program carries its news to the
-- plugin in the window where the game is made.
function Program.report(events: { any })
	ask("/report", HttpService:JSONEncode({ process = process(), events = events }))
end

-- What the playtests of this window told, and how much more there is that could also be from another window.
function Program.reports(): ({ any }, number)
	local answer = ask("/reports", HttpService:JSONEncode({ window = window, process = process() }))
	return answer.events, answer.unclear
end

-- Tries the fixes of these findings. Returns whether each one solves its problem without making another.
function Program.tryFixes(check: string, revision: number, findings: { number }): { boolean }
	return ask("/fix", HttpService:JSONEncode({ check = check, revision = revision, findings = findings })).good
end

return Program
