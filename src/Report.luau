-- Turns findings into groups, a one-line summary, plain text and a question for an AI.

local Report = {}

-- Most urgent first, with how the summary counts them.
local LABELS = {
	{ name = "Fix this", count = "to fix" },
	{ name = "Hackable", count = "hackable" },
	{ name = "Hidden code", count = "with hidden code" },
	{ name = "Bug", count = "likely to cause bugs" },
	{ name = "Check this", count = "to check" },
	{ name = "February 2027", count = "to change by February 2027" },
	{ name = "May 2027", count = "to change by May 2027" },
}
local MANY = 3
local LINES_AROUND, STEP_LINES_AROUND = 15, 8
local ORDER = {}
for index, label in LABELS do
	ORDER[label.name] = index
end

export type Place = { where: string?, line: number?, target: any, finding: any }
-- `meet` is one line where many of the problems in a group come together.
export type Meet = { where: string, line: number, count: number, target: any }
export type Group = { key: string, label: string, title: string, why: string, todo: string, places: { Place }, meet: Meet? }

-- In a big game, twenty problems can all pass through one function. Fixing it there is far less work.
local function findMeet(places: { Place }): Meet?
	local count: { [string]: Meet } = {}
	local best: Meet? = nil
	for _, place in places do
		local path = place.finding.path
		local step = if path then path[#path] else nil
		if step then
			local key = step.where .. ":" .. step.line
			local meet = count[key] or { where = step.where, line = step.line, count = 0, target = step.target }
			count[key] = meet
			meet.count += 1
			if meet.count >= MANY and (not best or meet.count > best.count) then
				best = meet
			end
		end
	end
	return best
end

function Report.meetText(meet: Meet): string
	return `{meet.count} of these meet at {meet.where}, line {meet.line}. Look there first: one fix there may solve them all.`
end

function Report.group(findings): { Group }
	local groups: { Group } = {}
	local byKey: { [string]: Group } = {}
	for _, finding in findings do
		local key = finding.rule .. finding.why .. finding.todo
		local group = byKey[key]
		if not group then
			group = { key = key, label = finding.label, title = finding.title, why = finding.why, todo = finding.todo, places = {}, meet = nil }
			byKey[key] = group
			table.insert(groups, group)
		end
		table.insert(group.places, { where = finding.where, line = finding.line, target = finding.target, finding = finding })
	end
	local position = {}
	for index, group in groups do
		position[group] = index
		group.meet = findMeet(group.places)
	end
	table.sort(groups, function(a, b)
		if ORDER[a.label] ~= ORDER[b.label] then
			return ORDER[a.label] < ORDER[b.label]
		end
		return position[a] < position[b]
	end)
	return groups
end

-- Names a finding in a way that survives edits elsewhere in the script, so it can be ignored for good.
function Report.key(finding): string
	return `{finding.rule}|{finding.where or ""}|{finding.code or ""}`
end

-- Which findings to show. `text` is looked for in everything a person can read about a finding.
export type Filter = { text: string, label: string?, inside: { Instance }?, new: boolean }

function Report.matches(finding, filter: Filter): boolean
	if filter.label and finding.label ~= filter.label then
		return false
	end
	if filter.new and not finding.new then
		return false
	end
	if filter.inside then
		local found = false
		for _, object in filter.inside do
			found = found or (finding.target ~= nil and (finding.target == object or finding.target:IsDescendantOf(object)))
		end
		if not found then
			return false
		end
	end
	if filter.text == "" then
		return true
	end
	-- Every word has to be somewhere, in any order.
	local all = string.lower(table.concat({ finding.title, finding.why, finding.label, finding.where or "", finding.code or "", finding.note or "" }, "\n"))
	for word in string.gmatch(string.lower(filter.text), "%S+") do
		if not string.find(all, word, 1, true) then
			return false
		end
	end
	return true
end

-- How many findings have each label, with the most urgent label first.
function Report.count(findings): { { label: string, count: number } }
	local count, list = {}, {}
	for _, finding in findings do
		count[finding.label] = (count[finding.label] or 0) + 1
	end
	for _, label in LABELS do
		if count[label.name] then
			table.insert(list, { label = label.name, count = count[label.name] })
		end
	end
	return list
end

function Report.summary(findings, scripts: number, unread: number): string
	local text = `Checked {scripts} {if scripts == 1 then "script" else "scripts"}. `
	if #findings == 0 then
		text ..= "Nothing found by these checks. That doesn't mean Roblox will agree."
	else
		local parts = {}
		for _, entry in Report.count(findings) do
			table.insert(parts, `{entry.count} {LABELS[ORDER[entry.label]].count}`)
		end
		text ..= table.concat(parts, ", ") .. "."
	end
	if unread > 0 then
		text ..= ` {unread} {if unread == 1 then "script" else "scripts"} couldn't be read.`
	end
	return text
end

function Report.placeText(place: Place): string
	return (place.where or "?") .. (if place.line then `, line {place.line}` else "")
end

function Report.stepText(step): string
	return `then {step.where}, line {step.line}`
end

function Report.toText(findings, scripts: number, unread: number): string
	local lines = { "Chat Rule Checker", Report.summary(findings, scripts, unread), "" }
	for _, group in Report.group(findings) do
		table.insert(lines, `{string.upper(group.label)}: {group.title}`)
		table.insert(lines, group.why)
		table.insert(lines, "What to do: " .. group.todo)
		if group.meet then
			table.insert(lines, Report.meetText(group.meet))
		end
		for _, place in group.places do
			table.insert(lines, "- " .. Report.placeText(place))
			for _, text in { place.finding.note or "", place.finding.code or "" } do
				if text ~= "" then
					table.insert(lines, "    " .. text)
				end
			end
			for index, step in place.finding.path or {} do
				if index > 1 then
					table.insert(lines, "    " .. Report.stepText(step))
					table.insert(lines, "        " .. step.code)
				end
			end
		end
		table.insert(lines, "")
	end
	table.insert(lines, "This tool reads your scripts and can miss things. It can't tell you how Roblox will judge your game.")
	return table.concat(lines, "\n")
end

local function excerpt(source: string, line: number, around: number): string
	local lines = string.split(source, "\n")
	local first, last = math.max(1, line - around), math.min(#lines, line + around)
	return `Lines {first} to {last}:\n\`\`\`lua\n{table.concat(lines, "\n", first, last)}\n\`\`\``
end

-- A question about one problem. `sourceOf` gives the text of a script that the problem passes through.
function Report.askAI(source: string, finding, sourceOf: (any) -> string?): string
	local line = finding.line or 1
	-- The AI can only judge a problem that travels if it sees every script on the way.
	local way = ""
	for index, step in finding.path or {} do
		local text = if index > 1 then sourceOf(step) else nil
		if text then
			way ..= `\n\nThen it goes to {step.where}, line {step.line}:\n{step.code}\n{excerpt(text, step.line, STEP_LINES_AROUND)}`
		end
	end
	return table.concat({
		"I'm making a Roblox game and I'm a beginner. A checker found a possible problem in my code.",
		"",
		`Script: {finding.where or "?"}, line {line}`,
		`Problem: {finding.title}` .. (if finding.note then ` ({finding.note})` else ""),
		finding.why,
		`Suggested fix: {finding.todo}`,
		"",
		excerpt(source, line, LINES_AROUND) .. way,
		"",
		"Explain the cause before changing anything. If this isn't really a problem, tell me why.",
		"If it is, show me the smallest change that fixes it, and tell me how to test it in Studio.",
	}, "\n")
end

return Report
