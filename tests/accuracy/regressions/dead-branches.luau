--@ family: beginner
--@ about: Variables that are still empty, and code that checks for that.
--@@ StarterPlayer.StarterPlayerScripts.Click (LocalScript)
local indicator = nil
local function clear()
	if indicator then
		indicator:Destroy() --! failing-line: fine | never runs while it is nil
	end
end
clear()
--@@ StarterPlayer.StarterPlayerScripts.Input (LocalScript)
local settings
task.spawn(function()
	if settings and settings.ready then
		settings.refresh() --! failing-line: fine
	end
	local size = settings and settings.size or 1 --! failing-line: fine
	print(size)
end)
--@@ StarterPlayer.StarterPlayerScripts.Early (LocalScript)
local resolve = nil
local function family(kind)
	if resolve == nil then
		return kind
	end
	return resolve(kind) --! failing-line: fine | it returned before
end
print(family(1))
--@@ StarterPlayer.StarterPlayerScripts.Real (LocalScript)
local target
target:Destroy() --! failing-line: confirmed
--@@ StarterPlayer.StarterPlayerScripts.Other (LocalScript)
local first = nil
if not first then
	first.Name = "x" --! failing-line: confirmed
end
--@@ StarterPlayer.StarterPlayerScripts.NotReturned (LocalScript)
local call = nil
if call == nil then
	print("nothing to call")
end
call() --! failing-line: confirmed
