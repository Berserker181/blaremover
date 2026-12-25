--@ family: shared module library
--@ about: Test tools and libraries that use getfenv and setfenv openly. 204 of these lines were called hidden code in Fusion.
--@@ ReplicatedStorage.Spec.Spring (ModuleScript)
return function()
	local it = getfenv().it --! hidden-code: fine | asks for a name that anybody can read here
	local describe = getfenv().describe --! hidden-code: fine
	describe("springs", function()
		it("stops", function()
			local expect = getfenv().expect --! hidden-code: fine
			expect(1).to.equal(1)
		end)
	end)
end
--@@ ReplicatedStorage.TestEZ.TestPlan (ModuleScript)
local TestPlan = {}
function TestPlan.run(callback, extra)
	local environment = getfenv(callback) --! hidden-code: fine | what the test itself can see
	for name, value in extra do
		environment[name] = value
	end
	setfenv(callback, environment) --! hidden-code: fine
	callback()
end
if setfenv then --! hidden-code: fine | only asks if it exists
	TestPlan.old = true
end
return TestPlan
--@@ ServerScriptService.Sandbox (Script)
local safe = {
	print = print,
	loadstring = nil, --! hidden-code: fine | a name in a table
	getfenv = nil, --! hidden-code: fine
}
local own = getfenv() --! hidden-code: fine | only reads one plain name
print(own.script.Name, safe.print)
--@@ ServerScriptService.Computed (Script)
local names = getfenv() --! hidden-code #1: confirmed | picks a function by a name made of numbers
names[string.char(114, 101) .. "quire"](123) --! hidden-code #1: confirmed
--@@ ServerScriptService.Direct (Script)
getfenv()["require"](6677889911) --! hidden-code: confirmed
--@@ ServerScriptService.Plain (Script)
getfenv(0).loadstring("print(1)")() --! hidden-code: confirmed
--@@ ServerScriptService.OfFunction (Script)
local key = script.Name
getfenv(function() end)[key](1234567) --! hidden-code: confirmed
--@@ ServerScriptService.Renamed (Script)
local look = getfenv --! hidden-code: confirmed | another name for it
look()[script.Name](55)
--@@ ServerScriptService.OwnNames (Script)
setfenv(1, { a = require, b = 99118822 }) --! hidden-code #own: confirmed
a(b) --! hidden-code #own: confirmed
--@@ ServerScriptService.Handed (Script)
local names = getfenv() --! hidden-code: confirmed | the names go somewhere else
script.Parent.Helper:Fire(names)
--@@ ServerScriptService.Loads (Script)
local run = loadstring --! hidden-code: confirmed
run("print(1)")()
--@@ ServerScriptService.LoadsSafely (Script)
local ok, fn = pcall(loadstring, "return 1") --! hidden-code: confirmed
--@@ ServerScriptService.Harness (ModuleScript)
return function(spec, expect)
	getfenv(spec).expect = expect --! hidden-code: fine | gives a test its functions
	getfenv().leftover = nil --! hidden-code: fine | takes a name away
	return setfenv(spec, table.freeze(getfenv(spec))) --! hidden-code: fine
end
--@@ ReplicatedStorage.Spec.Vectors (ModuleScript)
return function()
	xdescribe("later", function() end) --! failing-line: fine | the test tool sets these names
	fdescribe("vectors", function()
		xit("waits", function() end) --! failing-line: fine
		it("refuses text", function()
			expect(function()
				return Vector3.new(1, 2, 3) * nil --! failing-line: fine | the test wants this error
			end).to.throw()
			return Vector3.new(1, 2, 3) * nil --! failing-line: confirmed
		end)
	end)
	fail("not done") --! failing-line: fine
end
