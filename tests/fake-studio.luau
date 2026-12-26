-- A small stand-in for Roblox Studio, so that the plugin can be tested without it. `newStudio` makes a fresh one.
-- It is strict where Studio is strict: unknown properties, wrong services, nil values, destroyed things and
-- settings that would damage the settings file all stop with an error.
-- It does not prove how the plugin looks. tests/studio-check.luau does that in the real Studio.
local Json = require("./Json")

local realClock = os.clock

-- Values -------------------------------------------------------------------------

local enumMeta
enumMeta = { __index = function(self, key)
	local item = setmetatable({ Name = key }, enumMeta)
	rawset(self, key, item)
	return item
end }
local fakeEnum: any = setmetatable({}, enumMeta)

local vectorMeta: any = {}
local function newVector(x: number, y: number, z: number): any
	return setmetatable({ X = x, Y = y, Z = z }, vectorMeta)
end
vectorMeta.__add = function(a, b) return newVector(a.X + b.X, a.Y + b.Y, a.Z + b.Z) end
vectorMeta.__sub = function(a, b) return newVector(a.X - b.X, a.Y - b.Y, a.Z - b.Z) end
vectorMeta.__index = function(self, key)
	assert(key == "Magnitude", key .. " is not a valid member of Vector3")
	return math.sqrt(self.X ^ 2 + self.Y ^ 2 + self.Z ^ 2)
end
local function record(kind: string): any
	return function(...) return { kind = kind, ... } end
end
local colorMeta: any = {}
local function newColor(r: number, g: number, b: number): any
	return setmetatable({ kind = "Color3", R = r, G = g, B = b }, colorMeta)
end
local function fromRGB(r: number, g: number, b: number): any return newColor(r / 255, g / 255, b / 255) end
colorMeta.__index = { Lerp = function(self, other, part)
	return newColor(self.R + (other.R - self.R) * part, self.G + (other.G - self.G) * part, self.B + (other.B - self.B) * part)
end }
local flatMeta: any = {}
local function newFlat(x: number, y: number): any return setmetatable({ kind = "Vector2", X = x, Y = y }, flatMeta) end
flatMeta.__sub = function(a, b) return newFlat(a.X - b.X, a.Y - b.Y) end
-- What Studio's themes look like, roughly. tests/studio-check.luau looks at the real ones.
local THEMES = {
	Dark = {
		MainBackground = fromRGB(25, 26, 31), MainText = fromRGB(188, 190, 200), InputFieldBackground = fromRGB(40, 41, 49), DimmedText = fromRGB(106, 111, 129),
		LinkText = fromRGB(82, 139, 255), DialogMainButton = fromRGB(51, 95, 255), DialogMainButtonText = fromRGB(255, 255, 255),
	},
	Light = {
		MainBackground = fromRGB(255, 255, 255), MainText = fromRGB(0, 0, 0), InputFieldBackground = fromRGB(255, 255, 255), DimmedText = fromRGB(106, 111, 129),
		LinkText = fromRGB(82, 139, 255), DialogMainButton = fromRGB(51, 95, 255), DialogMainButtonText = fromRGB(255, 255, 255),
	},
}

-- Classes ------------------------------------------------------------------------

local GUI = { Size = "", Position = "", AutomaticSize = "", BackgroundColor3 = "", BackgroundTransparency = 0, BorderSizePixel = 1, LayoutOrder = 0, Visible = true, ZIndex = 1, AnchorPoint = "", ClipsDescendants = false, AbsoluteSize = newFlat(380, 560), AbsolutePosition = newFlat(0, 0) }
local TEXT = { Text = "", Font = "", TextSize = 14, TextWrapped = false, TextXAlignment = "", TextYAlignment = "", TextColor3 = "", TextBounds = newFlat(50, 14) }
local PART = { Position = newVector(0, 0, 0), Size = newVector(4, 1, 2), Anchored = false, CanCollide = true }
local SCRIPT = { Source = "", Enabled = true, RunContext = fakeEnum.RunContext.Legacy }
local function class(...): any
	local all = { Name = "", Archivable = true }
	for _, part in { ... } :: { any } do
		for key, value in part do all[key] = value end
	end
	return all
end
local CLASSES: { [string]: any } = {
	Script = class(SCRIPT), LocalScript = class(SCRIPT), ModuleScript = class({ Source = "" }),
	Folder = class(), StarterPlayerScripts = class(), Terrain = class(PART), Camera = class(), Model = class(), Configuration = class(), RemoteEvent = class(), RemoteFunction = class(), UnreliableRemoteEvent = class(), BindableEvent = class(), BindableFunction = class(), Sound = class(), Humanoid = class({ Health = 100 }),
	Part = class(PART), WedgePart = class(PART), MeshPart = class(PART), UnionOperation = class(PART), Seat = class(PART),
	SpawnLocation = class(PART, { Enabled = true, Neutral = true, TeamColor = { Number = 194 } }),
	Team = class({ TeamColor = { Number = 194 } }), Tool = class({ RequiresHandle = true }),
	IntValue = class({ Value = 0 }), NumberValue = class({ Value = 0 }), StringValue = class({ Value = "" }), ObjectValue = class({ Value = false }),
	Player = class({ Neutral = true, TeamColor = { Number = 194 }, Character = false }),
	ScreenGui = class({ Enabled = true }), BillboardGui = class({ Enabled = true }),
	Frame = class(GUI), ScrollingFrame = class(GUI, { Active = true, ScrollBarThickness = 12, CanvasSize = "", CanvasPosition = newFlat(0, 0), AutomaticCanvasSize = "", ScrollingDirection = "", ScrollBarImageColor3 = "" }),
	TextLabel = class(GUI, TEXT), TextButton = class(GUI, TEXT, { AutoButtonColor = true }),
	TextBox = class(GUI, TEXT, { ClearTextOnFocus = true, TextEditable = true, MultiLine = false, PlaceholderText = "", PlaceholderColor3 = "", SelectionStart = -1, CursorPosition = 1 }),
	UIListLayout = class({ SortOrder = "", Padding = "", FillDirection = "", Wraps = false, ItemLineAlignment = "", HorizontalAlignment = "", VerticalAlignment = "" }),
	UIStroke = class({ Color = "", Thickness = 1, ApplyStrokeMode = "" }), UIFlexItem = class({ FlexMode = "" }), UISizeConstraint = class({ MaxSize = "" }),
	UIPadding = class({ PaddingTop = "", PaddingBottom = "", PaddingLeft = "", PaddingRight = "" }), UICorner = class({ CornerRadius = "" }),
	GetTextBoundsParams = class({ Text = "", Font = "", Size = 0, Width = 0 }),
	Game = class({ GameId = 0, PlaceId = 0 }), Widget = class({ Enabled = false, Title = "", ZIndexBehavior = "" }), Button = class({ ClickableWhenViewportHidden = false }),
	Workspace = class({ FallenPartsDestroyHeight = -500 }), TextChatService = class({ ChatVersion = fakeEnum.ChatVersion.TextChatService }), Players = class({ CharacterAutoLoads = true }),
}
for _, name in { "ReplicatedFirst", "ReplicatedStorage", "ServerScriptService", "ServerStorage", "StarterGui", "StarterPack", "StarterPlayer", "Chat", "Lighting", "SoundService", "Teams", "MaterialService", "JointsService", "LocalizationService", "TestService", "InsertService" } do
	CLASSES[name] = class()
end
local PARENTS = {
	LuaSourceContainer = { Script = true, LocalScript = true, ModuleScript = true },
	BasePart = { Part = true, WedgePart = true, MeshPart = true, UnionOperation = true, Seat = true, SpawnLocation = true },
	GuiObject = { Frame = true, ScrollingFrame = true, TextLabel = true, TextButton = true, TextBox = true },
}
local EVENTS = { DescendantAdded = true, DescendantRemoving = true, Activated = true, MouseEnter = true, MouseLeave = true, MouseButton1Down = true, MouseButton1Up = true, Focused = true, FocusLost = true, Click = true, CharacterAdded = true, PlayerAdded = true, OnServerEvent = true }

-- Roblox's Random, but simple.
local Random = { new = function(seed: number): any
	local state = seed
	local random = {}
	function random.NextNumber(_) state = (state * 16807 + 11) % 2147483647 return state / 2147483647 end
	function random.NextInteger(self, low, high) return low + math.floor(self:NextNumber() * (high - low + 1)) end
	return random
end }
local Vector3 = { new = newVector }

-- `options`: files (what settings are saved in), game (its number), name, legacyChat, running, startsAt (what the clock shows),
-- process (what a window and its playtests have in common), theme, server (the other studio, which is the server of the playtest in which this one is a player).
-- Measured in Studio 0.751 (docs/testing.md): two windows that were opened together started 18 ms apart, and their clocks
-- 733 ms. A playtest has the same numbers as its window.
local processes, windows = 0, 0
local function newProcess(): any
	processes += 1
	return { start = processes * 0.018, clock = processes * -0.733 }
end

local function newStudio(options: any?): any
	local set = options or {}
	local process = set.process or newProcess()
	local studio: any = { files = set.files or {}, writes = 0, marks = 0, connections = 0, requests = {}, latency = 0.01, programRuns = true, clockCost = 0, errors = {}, colors = 0, process = process }

	-- Time ---------------------------------------------------------------------------
	-- Everything that waits is put in one queue. Time only moves in `studio.wait`, so tests don't depend on speed.

	local now, order = 0, 0
	local queue: { any } = {}
	local function later(at: number, thread: any, request: any?, ...)
		order += 1
		table.insert(queue, { at = at, order = order, thread = thread, request = request, values = { ... } })
	end
	studio.longest = 0 -- The longest time without a pause, in which the real Studio would be frozen.
	local function resume(thread: any, ...)
		local started = realClock()
		local answer = table.pack(coroutine.resume(thread, ...))
		studio.longest = math.max(studio.longest, realClock() - started)
		if not answer[1] then
			-- Studio prints these in red and carries on. Tests fail on them.
			table.insert(studio.errors, tostring(answer[2]) .. "\n" .. debug.traceback(thread))
		elseif coroutine.status(thread) == "suspended" then
			if answer[2] == "wait" then
				later(now + math.max(answer[3], 1 / 60), thread)
			else
				later(now + studio.latency, thread, { answer[3], answer[4] })
			end
		end
	end
	local task = {
		wait = function(seconds: number?)
			local before = now
			coroutine.yield("wait", seconds or 0)
			return now - before
		end,
		spawn = function(work, ...)
			local thread = if type(work) == "function" then coroutine.create(work) else work
			resume(thread, ...)
			return thread
		end,
		delay = function(seconds, work, ...)
			local thread = coroutine.create(work)
			later(now + seconds, thread, nil, ...)
			return thread
		end,
	}
	-- Lets this much time pass.
	function studio.wait(seconds: number)
		local stop = now + seconds
		while true do
			local best
			for index, entry in queue do
				if entry.at <= stop and (not best or entry.at < queue[best].at or (entry.at == queue[best].at and entry.order < queue[best].order)) then
					best = index
				end
			end
			if not best then
				break
			end
			local entry = table.remove(queue, best) :: any
			now = math.max(now, entry.at)
			if entry.request then
				-- tests/plugin.rs answers this with the real checker program.
				if studio.onRequest then
					studio.onRequest(entry.request[1], entry.request[2])
				end
				if studio.programRuns then
					resume(entry.thread, coroutine.yield(entry.request[1], entry.request[2]))
				else
					resume(entry.thread, nil)
				end
			else
				resume(entry.thread, table.unpack(entry.values))
			end
		end
		now = stop
	end
	studio.now = function() return now end
	-- How long this process runs. Studio is open for a while before the plugin's first check.
	local function elapsed(): number return 1000 + (set.startsAt or 0) + now end

	local function signal(): any
		local handlers = {}
		return {
			Connect = function(_, handler)
				local connection = { handler = handler, Connected = true }
				function connection.Disconnect(self)
					if self.Connected then
						self.Connected = false
						studio.connections -= 1
						table.remove(handlers, table.find(handlers, self))
					end
				end
				studio.connections += 1
				table.insert(handlers, connection)
				return connection
			end,
			fire = function(...)
				for _, connection in table.clone(handlers) do
					if connection.Connected then task.spawn(connection.handler, ...) end
				end
			end,
			close = function()
				for _, connection in table.clone(handlers) do connection:Disconnect() end
			end,
		}
	end

	-- Things in the game ---------------------------------------------------------------

	local inside: any = setmetatable({}, { __mode = "k" }) -- What Studio knows about each instance.
	-- Studio's own history. As measured in Studio 0.751 (docs/testing.md): it never has the text of scripts in it, and
	-- a change that nobody recorded becomes a part of the next step.
	local recording: any = nil
	local loose: { any } = {} -- Changes that aren't in a step yet.
	local isFresh = true -- The first step in a place that was just opened is a step even without a change.
	local undoStack: { any }, redoStack: { any } = {}, {}
	local game: any

	local methods: any = {}
	function methods.GetChildren(self) return table.clone(inside[self].children) end
	function methods.GetDescendants(self)
		local all = {}
		local function add(object)
			for _, child in inside[object].children do
				table.insert(all, child)
				add(child)
			end
		end
		add(self)
		return all
	end
	function methods.FindFirstChild(self, name, deep)
		for _, child in inside[self].children do
			if child.Name == name then return child end
		end
		for _, child in if deep then methods.GetDescendants(self) else {} do
			if child.Name == name then return child end
		end
		return nil
	end
	-- What the server adds is copied to the players. The copy of a RemoteEvent brings news back to it.
	function methods.WaitForChild(self, name, seconds)
		local stop = now + (seconds or 0)
		while true do
			local child = methods.FindFirstChild(self, name)
			local place = if set.server and not child then set.server.services[self.Name] else nil
			local other = if place then place:FindFirstChild(name) else nil
			if other then
				child = studio.new(other.ClassName, name, self)
				inside[child].twin = other
			end
			if child or not set.server or now >= stop then return child end
			task.wait(0.05)
		end
	end
	function methods.FireServer(self, ...)
		-- Only plain values arrive, as copies.
		set.server.fireServer(inside[self].twin, Json.decode(Json.encode({ ... })))
	end
	function studio.fireServer(remote, values)
		if inside[remote].events.OnServerEvent then inside[remote].events.OnServerEvent.fire("Player", table.unpack(values)) end
	end
	function methods.FindFirstChildOfClass(self, name)
		for _, child in inside[self].children do
			if child.ClassName == name then return child end
		end
		return nil
	end
	function methods.IsA(self, wanted)
		local name = inside[self].class
		return wanted == name or wanted == "Instance" or (PARENTS[wanted] ~= nil and PARENTS[wanted][name] == true)
	end
	function methods.IsDescendantOf(self, other)
		local at = inside[self].props.Parent
		while at do
			if at == other then return true end
			at = inside[at].props.Parent
		end
		return false
	end
	function methods.Destroy(self)
		self.Parent = nil
		inside[self].locked = true
		for _, event in inside[self].events do event.close() end
		for _, child in table.clone(inside[self].children) do child:Destroy() end
	end
	function methods.GetPropertyChangedSignal(self, name)
		assert(CLASSES[inside[self].class][name] ~= nil, name .. " is not a valid property name")
		local events = inside[self].events
		events["Changed" .. name] = events["Changed" .. name] or signal()
		return events["Changed" .. name]
	end
	function methods.GetAttributes(self)
		local all = {}
		for key, value in inside[self].props do
			if string.sub(key, 1, 1) == "@" then all[string.sub(key, 2)] = value end
		end
		return all
	end
	function methods.GetTags(self) return table.clone(inside[self].tags) end
	function methods.AddTag(self, tag) table.insert(inside[self].tags, tag) end
	function methods.GetAttribute(self, name) return inside[self].props["@" .. name] end
	function methods.SetAttribute(self, name, value) studio.write(self, "@" .. name, value) end
	function methods.CaptureFocus(self)
		assert(self.ClassName == "TextBox")
		studio.focus = self
		self.Focused.fire()
	end
	function methods.SetActive(_, on) studio.active = on end
	function methods.GetConnectedParts(self) return if inside[self].attached then { self, inside[self].attached } else { self } end

	-- Tells everything around `object` that it, and what is in it, came or went.
	local function tellParents(parent: any, object: any, event: string)
		local at = parent
		while at do
			local listener = inside[at].events[event]
			if listener then
				listener.fire(object)
				for _, inner in object:GetDescendants() do listener.fire(inner) end
			end
			at = inside[at].props.Parent
		end
	end
	local function setParent(object: any, parent: any?)
		local mine = inside[object]
		local old = mine.props.Parent
		if old == parent then return end
		if old then
			tellParents(old, object, "DescendantRemoving")
			local children = inside[old].children
			table.remove(children, table.find(children, object))
		end
		mine.props.Parent = parent
		if parent then
			table.insert(inside[parent].children, object)
			tellParents(parent, object, "DescendantAdded")
		end
	end
	-- A change to the game that Studio's own Undo can take back.
	local function write(object: any, key: string, value: any)
		local mine = inside[object]
		if game and object ~= game and (object:IsDescendantOf(game) or key == "Parent" and value ~= nil and (value == game or value:IsDescendantOf(game))) then
			if string.sub(key, 1, 1) == "@" then studio.marks += 1 else studio.writes += 1 end
			if key ~= "Source" then
				table.insert(loose, { object = object, key = key, before = mine.props[key], after = value, at = now })
			end
		end
		if key == "Parent" then setParent(object, value) else mine.props[key] = value end
	end
	studio.write = write
	local meta: any = {}
	function meta.__index(self, key)
		local mine = inside[self]
		if methods[key] then return methods[key] end
		if mine.props[key] ~= nil then return mine.props[key] end
		if EVENTS[key] then
			mine.events[key] = mine.events[key] or signal()
			return mine.events[key]
		end
		if key == "Parent" then return nil end
		if key == "Character" or (key == "PrimaryPart" and mine.class == "Model") or (key == "Value" and mine.class == "ObjectValue") then return nil end
		local default = CLASSES[mine.class][key]
		if default == nil then error(`{key} is not a valid member of {mine.class} "{mine.props.Name}"`, 2) end
		return default
	end
	function meta.__newindex(self, key, value)
		if key == "Parent" and inside[self].class == "Terrain" and inside[self].props.Parent then error("Cannot change Parent of type Terrain") end
		local mine = inside[self]
		if key == "Parent" then
			if mine.locked and value ~= nil then error("The Parent property is locked", 2) end
		elseif CLASSES[mine.class][key] == nil then
			error(`{key} is not a valid member of {mine.class}`, 2)
		elseif value == nil then
			error(`{mine.class}.{key} was set to nil`, 2)
		end
		if key == "Visible" or key == "Text" or key == "Enabled" then assert(type(value) == (if key == "Text" then "string" else "boolean"), key .. " has the wrong type") end
		local before = self[key]
		write(self, key, value)
		if before ~= value and mine.events["Changed" .. key] then mine.events["Changed" .. key].fire() end
	end
	local function new(className: string, name: string?, parent: any?, props: any?): any
		assert(CLASSES[className], "unknown class " .. className)
		local object = setmetatable({}, meta)
		inside[object] = { class = className, children = {}, events = {}, tags = {}, props = { ClassName = className, Name = name or className } }
		for key, value in props or {} do
			if key == "attached" then inside[object].attached = value
			elseif key == "unreadable" then inside[object].unreadable = value
			else inside[object].props[key] = value end
		end
		if parent then object.Parent = parent end
		return object
	end
	studio.new = new

	game = new("Game", set.name or "Place1", nil, { GameId = set.game or 0, PlaceId = set.game or 0 })
	studio.game = game

	-- Services ---------------------------------------------------------------------------

	local services: any = {}
	studio.services = services
	for _, name in { "Workspace", "Players", "Lighting", "MaterialService", "ReplicatedFirst", "ReplicatedStorage", "ServerScriptService", "ServerStorage", "StarterGui", "StarterPack", "StarterPlayer", "Teams", "SoundService", "Chat", "TextChatService", "JointsService", "LocalizationService", "TestService", "InsertService" } do
		services[name] = new(name, name, game)
	end
	if set.legacyChat then services.TextChatService.ChatVersion = fakeEnum.ChatVersion.LegacyChatService end
	services.Workspace = nil
	local workspace = methods.FindFirstChild(game, "Workspace")
	inside[workspace].class, services.Workspace = "Workspace", workspace
	inside[workspace].props.GetPartBoundsInBox = function(_, box, size)
		local found = {}
		for _, part in workspace:GetDescendants() do
			if part:IsA("BasePart") then
				local away = part.Position - box.Position
				if math.abs(away.X) * 2 < part.Size.X + size.X and math.abs(away.Y) * 2 < part.Size.Y + size.Y and math.abs(away.Z) * 2 < part.Size.Z + size.Z then
					table.insert(found, part)
				end
			end
		end
		return found
	end
	inside[services.Players].props.GetPlayers = function() return services.Players:GetChildren() end
	services.RunService = { IsRunning = function() return set.running == true end, IsServer = function() return set.server == nil end, Heartbeat = signal() }
	-- The program is opened again. It knows nothing about the checks from before.
	function studio.restartProgram()
		local started: { [string]: boolean } = {}
		studio.answer = function(path, status, body, asked)
			if path == "/start" then
				started[Json.decode(body).check] = true
			elseif path ~= "/report" and path ~= "/reports" and not started[Json.decode(asked).check] then
				return 410, '{"error":"The checker program was restarted. Check your game again."}'
			end
			return status, body
		end
	end
	studio.setRunning = function(on) set.running = on end
	services.TextService = { GetTextBoundsAsync = function() return { X = 7, Y = 14 } end }
	services.GuiService = { ReducedMotionEnabled = false }
	-- Things are at their goal at once. `studio.moving` counts what would go on forever.
	studio.moving = 0
	services.TweenService = { Create = function(_, object, info, goal)
		local isForever = info[4] == -1
		return {
			Play = function()
				if isForever then studio.moving += 1 end
				for key, value in goal do object[key] = value end
			end,
			Cancel = function() if isForever then studio.moving -= 1 end end,
		}
	end }
	services.ScriptContext = { Error = signal() }
	-- Studio keeps the newest 512 lines of the output.
	local output: { any } = {}
	function studio.log(message: string, kind: string)
		table.insert(output, { message = message, messageType = fakeEnum.MessageType[kind], timestamp = studio.globals.os.time() })
		if #output > 512 then table.remove(output, 1) end
	end
	services.LogService = { GetLogHistory = function() return table.clone(output) end }
	-- A script of the game stops with an error, at one or more lines: `{ { where, line } }`. The output gets it too.
	function studio.scriptFails(message: string, places: { any }?, source: any?)
		studio.log(message, "MessageError")
		local trace = ""
		if places then
			studio.log("Stack Begin", "MessageInfo")
			for _, place in places do
				studio.log(`Script '{place[1]}', Line {place[2]}`, "MessageInfo")
				trace ..= `{place[1]}, line {place[2]}\n`
			end
			studio.log("Stack End", "MessageInfo")
		end
		services.ScriptContext.Error.fire(message, trace, source)
	end
	local activeChanged, active = signal(), nil
	services.StudioService = setmetatable({ GetPropertyChangedSignal = function(_, name)
		assert(name == "ActiveScript")
		return activeChanged
	end }, { __index = function(_, key)
		assert(key == "ActiveScript", key)
		return active
	end })
	-- The person goes to the tab of this script, or away from all scripts.
	function studio.openScript(target)
		active = target
		activeChanged.fire()
		studio.wait(0.1)
	end
	studio.testing = { EditModeActive = true, changed = signal() }
	services.StudioTestService = setmetatable({ GetPropertyChangedSignal = function(_, name)
		assert(name == "EditModeActive")
		return studio.testing.changed
	end }, { __index = studio.testing })
	function studio.setEditMode(on)
		studio.testing.EditModeActive = on
		studio.testing.changed.fire()
	end
	local selected: { any } = {}
	services.Selection = {
		SelectionChanged = signal(),
		Get = function() return table.clone(selected) end,
		Set = function(_, list)
			selected = table.clone(list)
			services.Selection.SelectionChanged.fire()
		end,
	}
	services.HttpService = {
		GenerateGUID = function(_, braces)
			assert(braces == false)
			windows += 1
			return `window-{windows}`
		end,
		JSONEncode = function(_, value) return Json.encode(value) end,
		JSONDecode = function(_, text) return Json.decode(text) end,
		RequestAsync = function(_, request)
			if set.server then error("Http requests can only be executed by game server") end
			assert(request.Method == "POST" and #request.Body <= 1024 * 1024, "Studio would refuse this request")
			local path = string.match(request.Url, "^http://localhost:%d+(/.*)$")
			assert(path, "Studio would refuse this address")
			table.insert(studio.requests, path)
			local status, body = coroutine.yield("http", path, request.Body)
			if not status then error("HttpError: ConnectFail") end
			if studio.answer then status, body = studio.answer(path, status, body, request.Body) end
			return { Success = status == 200, StatusCode = status, Body = body }
		end,
	}
	local documents: { any } = {}
	local function newDocument(target: any, line: number): any
		local document = { IsCommandBar = function() return false end, GetScript = function() return target end, GetSelectionStart = function() return line, 1 end, GetText = function() return target.Source end }
		function document.EditTextAsync(_, text, startLine, startCharacter, endLine, endCharacter)
			local lines = string.split(target.Source, "\n")
			local before = table.concat(lines, "\n", 1, startLine - 1) .. (if startLine > 1 then "\n" else "") .. string.sub(lines[startLine], 1, startCharacter - 1)
			local after = string.sub(lines[endLine], endCharacter) .. (if endLine < #lines then "\n" else "") .. table.concat(lines, "\n", endLine + 1)
			studio.type(target, before .. text .. after)
			return true, nil
		end
		function document.CloseAsync()
			table.remove(documents, table.find(documents, document))
			if active == target then
				active = nil
				activeChanged.fire()
			end
			return true, nil
		end
		return document
	end
	services.ScriptEditorService = {
		TextDocumentDidChange = signal(),
		GetScriptDocuments = function() return table.clone(documents) end,
		FindScriptDocument = function(_, target)
			for _, document in documents do
				if document.GetScript() == target then return document end
			end
			return nil
		end,
		GetEditorSource = function(_, target)
			if inside[target].unreadable then error("locked") end
			assert(target:IsA("LuaSourceContainer"), "not a script")
			return target.Source
		end,
		UpdateSourceAsync = function(_, target, callback)
			if studio.refuseEdits then error("this script can't be edited") end
			local text = callback(target.Source)
			if text then write(target, "Source", text) end
		end,
		OpenScriptDocumentAsync = function(_, target, options)
			if studio.refuseOpening then return false, "too many tabs" end
			local line = if options then options.HighlightRange.Start.Line else 1
			studio.opened = `{target.Name}:{line}`
			local open = services.ScriptEditorService:FindScriptDocument(target)
			if open then table.remove(documents, table.find(documents, open)) end
			table.insert(documents, newDocument(target, line))
			active = target
			activeChanged.fire()
			return true, nil
		end,
	}
	-- The person types in a script.
	function studio.type(target, source)
		inside[target].props.Source = source
		services.ScriptEditorService.TextDocumentDidChange.fire({ IsCommandBar = function() return false end, GetScript = function() return target end }, {})
	end
	-- Something else changes a script without telling anyone.
	function studio.setSource(target, source) inside[target].props.Source = source end

	local function apply(list: { any }, back: boolean)
		for index = if back then #list else 1, if back then 1 else #list, if back then -1 else 1 do
			local change = list[index]
			local value = if back then change.before else change.after
			if change.key == "Parent" then setParent(change.object, value) else inside[change.object].props[change.key] = value end
		end
	end
	-- Whether these changes make a step. What comes and goes in the same moment doesn't. If it was there for a while, it
	-- does, also if nothing is left of it.
	local function doAnything(list: { any }): boolean
		local first, last = {}, {}
		for index, change in list do
			local id = change.key
			first[id], last[id] = first[id] or {}, last[id] or {}
			if first[id][change.object] == nil then first[id][change.object] = { change.before } end
			last[id][change.object] = change.after
			if index == #list or list[index + 1].at ~= change.at then
				for key, objects in first do
					for object, before in objects do
						if before[1] ~= last[key][object] then return true end
					end
				end
				first, last = {}, {}
			end
		end
		return false
	end
	local function endStep(name: string)
		local isStep = doAnything(loose)
		if isStep or isFresh then
			table.insert(undoStack, { name = name, changes = loose, isStep = isStep })
			redoStack = {}
		end
		loose, isFresh = {}, false
	end
	services.ChangeHistoryService = {
		OnUndo = signal(), OnRedo = signal(),
		Undo = function() assert(studio.undo(), "Attempt to unplay before the change history") end,
		Redo = function() assert(studio.redo(), "Attempt to play beyond change history") end,
		GetCanUndo = function() return #undoStack > 0, if #undoStack > 0 then undoStack[#undoStack].name else nil end,
		GetCanRedo = function() return #redoStack > 0, if #redoStack > 0 then redoStack[#redoStack].name else nil end,
		IsRecordingInProgress = function() return recording ~= nil end,
		SetWaypoint = function(_, name)
			assert(type(name) == "string")
			endStep(name)
		end,
		TryBeginRecording = function(_, name, shown)
			assert(type(name) == "string" and (shown == nil or type(shown) == "string"))
			if recording or studio.refuseRecording or set.running then return nil end
			recording = { name = name, from = #loose + 1 }
			return "recording"
		end,
		FinishRecording = function(_, id, how)
			assert(id == "recording" and recording, "no such recording")
			local done = recording
			recording = nil
			if how == fakeEnum.FinishRecordingOperation.Cancel then
				local mine = table.move(loose, done.from, #loose, 1, {})
				for index = #loose, done.from, -1 do loose[index] = nil end
				apply(mine, true)
			else
				-- Append makes a step of its own too, whatever Studio's manual says.
				endStep(done.name)
			end
		end,
	}
	studio.isRecording = function() return recording ~= nil end
	-- How many steps there are, without the empty one that Studio makes in a place that was just opened.
	function studio.undoSteps(): number
		local count = 0
		for _, step in undoStack do count += if step.isStep then 1 else 0 end
		return count
	end
	-- The person presses Ctrl+Z or Ctrl+Y in Studio. Returns whether there was a step.
	function studio.undo(): boolean
		local step = table.remove(undoStack)
		if not step then return false end
		apply(loose, true)
		loose = {}
		apply(step.changes, true)
		table.insert(redoStack, step)
		services.ChangeHistoryService.OnUndo.fire(step.name)
		return true
	end
	function studio.redo(): boolean
		local step = table.remove(redoStack)
		if not step then return false end
		apply(step.changes, false)
		table.insert(undoStack, step)
		services.ChangeHistoryService.OnRedo.fire(step.name)
		return true
	end
	-- What was in the place before the plugin started is no step.
	function studio.startHistory()
		loose = {}
	end
	inside[game].props.GetService = function(_, name)
		local found = services[name]
		if found == nil or (studio.missing or {})[name] then error(`'{name}' is not a valid Service name`) end
		return found
	end

	-- The plugin's side ----------------------------------------------------------------------

	studio.theme, studio.themeChanged = set.theme or "Dark", signal()
	studio.button, studio.widget = new("Button"), new("Widget")
	studio.actions = {}
	studio.unloading = signal()
	studio.globals = {
		game = game, workspace = workspace, Enum = fakeEnum, task = task,
		os = { clock = function()
			now += studio.clockCost
			return if studio.realTime then realClock() else elapsed() + process.clock
		end, time = function() return math.floor(1_800_000_000 + (set.startsAt or 0) + now) end },
		elapsedTime = elapsed,
		DateTime = { now = function() return { UnixTimestampMillis = math.floor((1_800_000_000 + process.start + elapsed()) * 1000) } end },
		Instance = { new = function(name) return new(name) end },
		Vector3 = Vector3,
		CFrame = { new = function(position) return { Position = position } end },
		Color3 = { new = newColor, fromRGB = fromRGB }, UDim = { new = record("UDim") }, Vector2 = { new = newFlat, zero = newFlat(0, 0) }, TweenInfo = { new = record("TweenInfo") },
		UDim2 = { new = record("UDim2"), fromScale = function(x, y) return { kind = "UDim2", x, 0, y, 0 } end, fromOffset = function(x, y) return { kind = "UDim2", 0, x, 0, y } end },
		Font = { fromEnum = record("Font") }, DockWidgetPluginGuiInfo = { new = record("Info") },
		version = function() return "0.751.0.1" end,
		print = function(...) (studio.print or print)(...) end,
		settings = function()
			return { Studio = { ThemeChanged = studio.themeChanged, Theme = { GetColor = function(_, color)
				studio.colors += 1
				return assert(THEMES[studio.theme][color.Name], "no colour for " .. color.Name)
			end } } }
		end,
		plugin = {
			Unloading = studio.unloading,
			GetSetting = function(_, key)
				local text = studio.files[key]
				return if text == nil then nil else Json.decode(text)
			end,
			SetSetting = function(_, key, value)
				if studio.refuseSettings then error("disk full") end
				-- Studio writes a broken file for keys like this, and then every setting of the plugin is lost.
				local function checkKey(name)
					assert(not string.find(tostring(name), '[."\n\\]'), "this key damages the settings file: " .. tostring(name))
				end
				-- Studio also turns lists into maps, and a backslash in a value damages the file too.
				local function asMap(list)
					local map = {}
					for name, inner in list do
						checkKey(name)
						assert(type(inner) ~= "string" or not string.find(inner, '["\n\\]'), "this value damages the settings file")
						map[tostring(name)] = if type(inner) == "table" then asMap(inner) else inner
					end
					return map
				end
				checkKey(key)
				if type(value) == "table" then
					value = asMap(value)
				end
				studio.files[key] = if value == nil then nil elseif next(value) == nil then "{}" else Json.encode(value)
			end,
			CreateToolbar = function() return { CreateButton = function(_, id, tip, icon, text)
				assert(id and tip and icon and text)
				return studio.button
			end } end,
			CreateDockWidgetPluginGuiAsync = function() return studio.widget end,
			CreatePluginAction = function(_, id, text, tip, icon, allowed)
				assert(id and text and tip and icon and allowed and not studio.actions[id])
				studio.actions[id] = { Triggered = signal() }
				return studio.actions[id]
			end,
		},
	}

	-- What the person can see and do -----------------------------------------------------------

	local function isShown(object)
		local at = object
		while at and at ~= studio.widget do
			if at.Visible == false then return false end
			at = at.Parent
		end
		return true
	end
	-- Finds something on screen. With `after`, it must come after that other text.
	function studio.find(text: string, after: string?): any
		local ready = after == nil
		local seen = {}
		-- In the order of the page, not the order of creation.
		local function look(parent)
			local list = parent:GetChildren()
			local place = {}
			for index, child in list do place[child] = index end
			table.sort(list, function(a, b)
				local first = if CLASSES[a.ClassName].LayoutOrder then a.LayoutOrder else 0
				local second = if CLASSES[b.ClassName].LayoutOrder then b.LayoutOrder else 0
				return if first ~= second then first < second else place[a] < place[b]
			end)
			for _, object in list do
				if CLASSES[object.ClassName].Text ~= nil and isShown(object) then
					table.insert(seen, object.Text)
					if not ready then
						ready = string.find(object.Text, after :: string, 1, true) ~= nil
					elseif string.find(object.Text, text, 1, true) then
						return object
					end
				end
				local found = look(object)
				if found then return found end
			end
			return nil
		end
		return look(studio.widget) or error(`not on screen: {text}\nOn screen:\n{table.concat(seen, "\n")}`, 0)
	end
	function studio.sees(text: string, after: string?): boolean return (pcall(studio.find, text, after)) end
	function studio.press(text: string, after: string?, seconds: number?)
		studio.buttonOf(text, after).Activated.fire()
		studio.wait(seconds or 5)
	end
	-- A click on a label goes to the button that it is on.
	function studio.buttonOf(text: string, after: string?): any
		local at = studio.find(text, after)
		while at.ClassName ~= "TextButton" do
			at = assert(at.Parent, "not on a button: " .. text)
		end
		return at
	end
	-- The mouse rests on something.
	function studio.hover(text: string, after: string?)
		studio.buttonOf(text, after).MouseEnter.fire()
		studio.wait(1)
	end
	function studio.resize(width: number, height: number)
		for _, object in studio.widget:GetChildren() do object.AbsoluteSize = newFlat(width, height) end
	end
	function studio.setTheme(name: string)
		studio.theme = name
		studio.themeChanged.fire()
	end
	-- Opens every group of problems.
	function studio.openAll()
		while studio.sees("▶") do studio.press("▶", nil, 0) end
	end
	function studio.fill(target: any, text: string)
		target.Text = text
		studio.wait(1)
	end
	return studio
end
