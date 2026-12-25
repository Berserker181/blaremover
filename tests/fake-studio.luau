-- A small stand-in for Roblox Studio. It proves the plugin's own logic runs from start to finish.
-- It does not prove how the plugin looks or behaves in the real Studio.
local function signal()
	local handlers = {}
	return {
		Connect = function(_, f) table.insert(handlers, f) return { Disconnect = function() end } end,
		fire = function(...) for _, f in handlers do f(...) end end,
	}
end
local enumMeta
enumMeta = { __index = function(self, key)
	local item = setmetatable({ Name = key }, enumMeta)
	rawset(self, key, item)
	return item
end }
local Enum: any = setmetatable({}, enumMeta)
local any: any = setmetatable({}, { __index = function() return function(...) return { ... } end end })
local Color3, UDim, UDim2, DockWidgetPluginGuiInfo = any, any, any, any
local SCRIPTS = { Script = true, LocalScript = true, ModuleScript = true }
local writes = 0 -- Changes made to the game itself. This must stay at zero.
local inGame = {}

local function new(className: string, name: string?, parent: any?, source: string?): any
	local props: any = { ClassName = className, Name = name or className, Source = source }
	local children = {}
	local object: any = {}
	local events = {}
	local methods = {
		GetChildren = function() return table.clone(children) end,
		GetDescendants = function()
			local all = {}
			for _, child in children do
				table.insert(all, child)
				for _, inner in child:GetDescendants() do table.insert(all, inner) end
			end
			return all
		end,
		GetFullName = function() return if props.Parent and props.Parent.ClassName ~= "Game" then props.Parent:GetFullName() .. "." .. props.Name else props.Name end,
		IsA = function(_, wanted) return wanted == className or (wanted == "LuaSourceContainer" and SCRIPTS[className] == true) end,
		IsDescendantOf = function(_, other)
			local current = props.Parent
			while current do
				if current == other then return true end
				current = current.Parent
			end
			return false
		end,
		Destroy = function() object.Parent = nil end,
		CaptureFocus = function() end,
		SetActive = function() end,
		GetPropertyChangedSignal = function() return signal() end,
		_children = children,
		_set = function(key, value) props[key] = value end,
	}
	setmetatable(object, {
		__index = function(_, key)
			if key == "Activated" or key == "Click" then
				events[key] = events[key] or signal()
				return events[key]
			end
			return if methods[key] ~= nil then methods[key] else props[key]
		end,
		__newindex = function(_, key, value)
			if inGame[object] then writes += 1 end
			-- Studio stops with an error here, so a missing colour must not go unnoticed.
			if value == nil and key ~= "Parent" then error(className .. "." .. key .. " was set to nil") end
			if key == "Parent" then
				if props.Parent then
					local index = table.find(props.Parent._children, object)
					if index then table.remove(props.Parent._children, index) end
				end
				if value then table.insert(value._children, object) end
			end
			props[key] = value
		end,
	})
	if parent then object.Parent = parent end
	return object
end
local Instance = { new = function(className) return new(className) end }

local game: any = new("Game")
local services = {}
local opened, selected, running = nil, nil, false
local function service(name) services[name] = new(name, name, game) return services[name] end
for _, name in { "Workspace", "ReplicatedFirst", "ReplicatedStorage", "ServerScriptService", "ServerStorage", "StarterGui", "StarterPack", "StarterPlayer", "Chat", "TextChatService", "Lighting", "SoundService", "Teams" } do service(name) end
services.TextChatService.ChatVersion = Enum.ChatVersion.LegacyChatService
services.RunService = { IsRunning = function() return running end }
services.TextService = { GetTextBoundsAsync = function() return { X = 7, Y = 14 } end }
services.Selection = { Set = function(_, list) selected = list[1] end }
-- Requests go to the real checker program: tests/plugin.rs answers every yield.
local Json = require("./Json")
local programRuns, requests = true, 0
services.HttpService = {
	JSONEncode = function(_, value) return Json.encode(value) end,
	JSONDecode = function(_, text) return Json.decode(text) end,
	RequestAsync = function(_, request)
		assert(request.Method == "POST" and #request.Body <= 1024 * 1024, "Studio would refuse this request")
		requests += 1
		if not programRuns then error("HttpError: ConnectFail") end
		local status, body = coroutine.yield(string.match(request.Url, "^http://localhost:%d+(/.*)$"), request.Body)
		return { Success = status == 200, StatusCode = status, Body = body }
	end,
}
services.ScriptEditorService = {
	GetEditorSource = function(_, target) if target.Source == nil then error("locked") end return target.Source end,
	UpdateSourceAsync = function(_, target, callback)
		local text = callback(target.Source)
		if text then rawset(target, "Source", nil) target._set("Source", text) end
	end,
	OpenScriptDocumentAsync = function(_, target, options) opened = target.Name .. ":" .. options.HighlightRange.Start.Line return true end,
}
rawset(game, "GetService", function(_, name) return services[name] or error("no service " .. name) end)
local settings = function() return { Studio = { ThemeChanged = signal(), Theme = { GetColor = function(_, color) return color end } } } end
local task = { wait = function() end }
local os = { clock = os.clock }
local toolbarButton = new("Button")
local widget = new("Widget")
widget.Enabled = false
local saved = {}
local plugin = {
	GetSetting = function(_, key) return saved[key] end,
	SetSetting = function(_, key, value) saved[key] = value end,
	CreateToolbar = function() return { CreateButton = function() return toolbarButton end } end,
	CreateDockWidgetPluginGuiAsync = function() return widget end,
	Unloading = signal(),
}

new("Script", "PetNames", services.ServerScriptService, "local r, pet = script.Rename, workspace.Pet r.OnServerEvent:Connect(function(player, petName)\n\tpet.Label.Text = petName\nend)")
new("Script", "Shop", services.ServerScriptService, "local r, Bank = script.Buy, require(script.Bank) r.OnServerEvent:Connect(function(player, amount)\n\tBank.give(player, amount)\nend)")
new("ModuleScript", "Bank", services.ServerStorage, "local Bank = {}\nfunction Bank.give(player, n)\n\tplayer.leaderstats.Cash.Value += n\nend\nreturn Bank")
new("Script", "  ", new("Part", "Tree", services.Workspace), "require(1234567890)")
new("LocalScript", "Lean", services.StarterPlayer, "local torso = script.Parent.Torso local neck = torso.Neck\ntorso.Neck.C0 = tilt")
new("Script", "Half", services.ServerScriptService, "if ready then\n\tprint('hi')")
new("Script", "Clean", services.ServerScriptService, "print('hi')")
new("Script", "Locked", services.ServerScriptService)
new("TextBox", "NameBox", new("ScreenGui", "PetMenu", services.StarterGui))
new("ModuleScript", "Adonis_Client", new("Model", "Adonis_Loader", services.ServerScriptService), "return 1")
for _, object in game:GetDescendants() do inGame[object] = true end
