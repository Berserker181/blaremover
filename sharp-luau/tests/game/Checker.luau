-- Lets the tests check scripts with the program, through the same requests as the plugin.
-- Whoever runs a test answers every yield with a status and a body.
local Fixes = require("../../../src/Fixes")
local Json = require("./Json")

local Checker = {}

local function ask(path: string, body: any): any
	local status, answer = coroutine.yield(path, Json.encode(body))
	assert(status == 200, answer)
	return Json.decode(answer)
end

type Script = { source: string, name: string?, where: string? }
type Context = { scripts: { Script }, numbers: { [string]: boolean }?, findings: { any }? }

function Checker.newContext(): Context
	return { scripts = {}, numbers = {}, findings = nil }
end

function Checker.collect(source: string, context: Context, name: string?, where: string?): Script
	local item = { source = source, name = name, where = where or name }
	table.insert(context.scripts, item)
	context.findings = nil
	return item
end

function Checker.forget(context: Context, item: Script)
	table.remove(context.scripts, assert(table.find(context.scripts, item)))
	context.findings = nil
end

-- Checks a whole game and remembers the answer until the game changes.
local function findings(context: Context): { any }
	if context.findings then
		return context.findings
	end
	local scripts, numbers = {}, {}
	for id, item in context.scripts do
		scripts[id] = { id = id, name = item.name or "", path = item.where or "", source = item.source }
	end
	for name in context.numbers or {} do
		table.insert(numbers, name)
	end
	local check = ask("/start", { protocol = 3 }).check
	ask("/scripts", { check = check, scripts = scripts })
	local found = ask("/check", { check = check, numbers = numbers, items = {} }).findings
	for _, finding in found do
		finding.check = check
	end
	context.findings = found
	return found
end

-- The findings in one script of a game, or in a script on its own.
function Checker.checkScript(source: string, context: Context?, name: string?): { any }
	local game = context or Checker.newContext()
	local id
	for index, item in game.scripts do
		if item.source == source and (name == nil or item.name == name) then
			id = index
		end
	end
	local extra = if id then nil else Checker.collect(source, game, name)
	id = id or #game.scripts
	local found = {}
	local all = findings(game)
	if extra then
		Checker.forget(game, extra)
	end
	for _, finding in all do
		-- The pieces of code in the tests use names that they don't explain. tests/server.rs has the
		-- tests for these two.
		if finding.script == id and finding.rule ~= "broken-script" and finding.rule ~= "failing-line" then
			table.insert(found, finding)
		end
	end
	return found
end

-- The fixed script, or nil if the fix doesn't work.
function Checker.fix(finding, source: string): string?
	local good = ask("/fix", { check = finding.check, findings = { finding.id } }).good[1]
	return if good then Fixes.apply(source, finding.edits) else nil
end

return Checker
