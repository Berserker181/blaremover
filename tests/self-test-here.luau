-- Runs the self-test for the real Studio (studio-check.luau) in the stand-in. `PLACE` is the test place's file.
local function fill(studio: any)
	studio.new("Terrain", "Terrain", studio.services.Workspace)
	studio.new("Camera", "Camera", studio.services.Workspace)
	local at: { any } = {}
	for class, name, source in string.gmatch(string.gsub(PLACE, "</Item>", '<Item class="" referent=""><Properties><string name="Name"></string></Properties>'), '<Item class="(%w*)" referent="%w*"><Properties><string name="Name">([^<]*)</string>(.-)</Properties>') do
		if class == "" then
			table.remove(at)
		else
			local text = string.match(source, "<!%[CDATA%[(.*)%]%]>")
			table.insert(at, if #at == 0 then studio.services[name] else studio.new(class, name, at[#at], if text then { Source = text } else nil))
		end
	end
end
local studio = newStudio({ name = "TestGame", legacyChat = true })
fill(studio)
local done, failed
function studio.print(...)
	local line = tostring((...))
	print(line)
	if line == "CRC WANT off" then
		studio.programRuns = false
	elseif line == "CRC WANT on" and not studio.programRuns then
		studio.programRuns = true
		studio.restartProgram()
	elseif string.find(line, "^CRC DONE") then
		done, failed = true, not string.find(line, " 0 failed", 1, true)
	end
end

-- Lets time pass in a copy, and passes its questions to the checker program on.
local function wait(copy: any, seconds: number)
	local thread = coroutine.create(function() copy.wait(seconds) end)
	local asked = table.pack(coroutine.resume(thread))
	while coroutine.status(thread) ~= "dead" do
		asked = table.pack(coroutine.resume(thread, coroutine.yield("http", asked[2], asked[3])))
	end
	assert(asked[1], asked[2])
end
-- The plugin starts this long after the scripts, as measured in Studio 0.751.
local STARTS_AFTER = { { "server", 0.16 }, { "client", 0.57 } } :: { any }
-- The real Studio plays a copy of the game, once for the server and once for the player, and the plugin runs in both.
studio.testing.ExecutePlayModeAsync = function()
	local answer
	local playing = {}
	for _, side in STARTS_AFTER do
		local isServer, delay = side[1] == "server", side[2]
		local copy = newStudio({ name = "TestGame", running = true, server = if isServer then nil else playing[1], legacyChat = true, files = studio.files, process = studio.process, startsAt = studio.now() })
		fill(copy)
		copy.print = studio.print
		copy.testing.EndTest = function(_, value) answer = value end
		local folder = if isServer then copy.services.ServerScriptService:FindFirstChild("Playtest") else copy.services.StarterPlayer:FindFirstChild("StarterPlayerScripts")
		local path = if isServer then "ServerScriptService.Playtest" else "Players.Ann.PlayerScripts"
		for _, item in folder:GetChildren() do
			local time = tonumber(string.match(item.Name, "^Fails(%d+)$"))
			if time then
				copy.globals.task.delay(time / 1000, function()
					local where, line = `{path}.{item.Name}`, if time == 0 then 2 else 3
					copy.scriptFails(`{where}:{line}: attempt to index nil with 'Length'`, { { where, line } })
				end)
			end
		end
		if isServer then
			copy.scriptFails("ServerScriptService.Playtest.FailsInside:2: attempt to index nil with 'Length'", { { "ServerScriptService.Playtest.FailsInside", 2 } })
			copy.scriptFails("Requested module experienced an error while loading", { { "ServerScriptService.Playtest.Asks", 1 } })
		end
		copy.globals.task.delay(delay, function() startPlugin(copy) end)
		table.insert(playing, copy)
	end
	studio.setEditMode(false)
	while not answer do
		studio.globals.task.wait(0.1)
		for _, copy in playing do wait(copy, 0.1) end
	end
	for _, copy in playing do
		for _, problem in copy.errors do table.insert(studio.errors, problem) end
		copy.unloading.fire()
	end
	studio.setEditMode(true)
	return answer
end

startPlugin(studio)
for _ = 1, 3000 do
	studio.wait(0.2)
	if done then break end
end
for _, problem in studio.errors do print("ERROR " .. problem) end
assert(done, "the self-test didn't end")
assert(not failed and #studio.errors == 0, "the self-test failed")
