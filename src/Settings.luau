-- What the plugin remembers after Studio is closed. Everything that is read is checked first, because the file can be damaged, and other versions of the plugin write to it too.

local Settings = {}
Settings.__index = Settings

local KEY = "ChatRuleChecker_Settings"
local DEFAULTS = {
	watch = true, -- Check again by itself when a script changes.
	models = true, -- Look at models as they are added.
	playtest = true, -- Collect errors and wrong spawns during a playtest.
}

export type Settings = typeof(setmetatable({} :: { plugin: any, values: { [string]: boolean }, ignoredKey: string, ignored: { [string]: boolean } }, Settings))

-- Studio's settings file can be damaged by keys with dots, quotes, line ends or backslashes, and code is full of those. So only a short code made from the text is kept.
function Settings.code(text: string): string
	local first, second = 7, 11
	for index = 1, #text do
		local byte = string.byte(text, index)
		first = (first * 31 + byte) % 4294967296
		second = (second * 131 + byte) % 4294967296
	end
	return string.format("%08x%08x", first, second)
end

-- `place` names the game, so that each game has its own list of ignored problems.
function Settings.new(plugin: any, place: string): Settings
	local self = setmetatable({ plugin = plugin, values = {}, ignoredKey = "ChatRuleChecker_Ignored_" .. place, ignored = {} }, Settings)
	self:load()
	return self
end

function Settings.load(self: Settings)
	local function read(key: string): { [any]: any }
		local ok, value = pcall(function()
			return self.plugin:GetSetting(key)
		end)
		return if ok and type(value) == "table" then value else {}
	end
	local values = read(KEY)
	for name, default in DEFAULTS do
		self.values[name] = if type(values[name]) == "boolean" then values[name] else default
	end
	self.ignored = {}
	for key, value in read(self.ignoredKey) do
		if type(key) == "string" and value == true then
			-- Versions before 2026-12-25 kept the text itself.
			self.ignored[if #key == 16 and not string.find(key, "%X") then key else Settings.code(key)] = true
		end
	end
end

local function write(self: Settings, key: string, value: any)
	-- Remembering is a convenience. If it fails, checking still works.
	pcall(function()
		self.plugin:SetSetting(key, value)
	end)
end

function Settings.get(self: Settings, name: string): boolean
	return self.values[name]
end

function Settings.set(self: Settings, name: string, value: boolean)
	assert(DEFAULTS[name] ~= nil and type(value) == "boolean", "unknown setting")
	self.values[name] = value
	write(self, KEY, self.values)
end

function Settings.isIgnored(self: Settings, key: string): boolean
	return self.ignored[Settings.code(key)] == true
end

function Settings.ignore(self: Settings, key: string)
	self.ignored[Settings.code(key)] = true
	write(self, self.ignoredKey, self.ignored)
end

function Settings.showIgnored(self: Settings)
	self.ignored = {}
	write(self, self.ignoredKey, self.ignored)
end

return Settings
