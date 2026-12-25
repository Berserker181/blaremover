-- Runs tests, here and in the real Studio. A failed test doesn't stop the others.
local tests: { any } = {}
-- `kind` is one of the kinds in docs/testing.md.
local function test(kind: string, name: string, body: () -> ())
	table.insert(tests, { kind = kind, name = name, body = body })
end
local function written(value: any): string
	if type(value) ~= "table" then return if type(value) == "string" then `"{value}"` else tostring(value) end
	local parts = {}
	for key, inner in value do table.insert(parts, `{written(key)}: {written(inner)}`) end
	table.sort(parts)
	return `\{{table.concat(parts, ", ")}}`
end
local function equal(got: any, wanted: any, what: string?)
	if written(got) ~= written(wanted) then
		error(`{what or "value"}: expected {written(wanted)}, got {written(got)}`, 2)
	end
end
-- Prints a line for each failure and one for each kind. Returns how many failed.
local function runTests(prefix: string, only: string?): number
	local passed, failed = {}, 0
	local kinds, count = {}, 0
	for _, entry in tests do
		if only and not string.find(`{entry.kind}: {entry.name}`, only, 1, true) then continue end
		count += 1
		local ok, problem = pcall(entry.body)
		if not passed[entry.kind] then
			passed[entry.kind] = { good = 0, all = 0 }
			table.insert(kinds, entry.kind)
		end
		passed[entry.kind].all += 1
		if ok then
			passed[entry.kind].good += 1
		else
			failed += 1
			print(`{prefix}FAILED {entry.kind}: {entry.name}\n    {tostring(problem)}`)
		end
	end
	for _, kind in kinds do print(`{prefix}{kind}: {passed[kind].good} of {passed[kind].all} passed`) end
	print(`{prefix}{count - failed} of {count} tests passed`)
	return failed
end
