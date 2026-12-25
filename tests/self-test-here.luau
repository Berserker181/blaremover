-- Runs the self-test for the real Studio (studio-check.luau) in the stand-in. `PLACE` is the test place's file.
local function fill(studio: any)
	for class, name, source in string.gmatch(PLACE, '<Item class="(%w+)" referent="%w+"><Properties><string name="Name">([^<]*)</string><ProtectedString name="Source"><!%[CDATA%[(.-)%]%]>') do
		studio.new(class, name, studio.services.ServerScriptService, { Source = source })
	end
	studio.new("Folder", "ChatRuleCheckerTestPlace", studio.services.ServerStorage)
end

local studio = newStudio({ name = "TestGame" })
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

-- The real Studio plays a copy of the game in which the plugin runs too.
local playing: any
studio.testing.ExecutePlayModeAsync = function()
	studio.setEditMode(false)
	playing = newStudio({ name = "TestGame", running = true, files = studio.files })
	fill(playing)
	playing.print = studio.print
	local answer
	playing.testing.EndTest = function(_, value) answer = value end
	studio.play(playing)
	while not answer do
		studio.globals.task.wait(0.1)
		playing.wait(0.1)
	end
	playing.unloading.fire()
	playing = nil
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
