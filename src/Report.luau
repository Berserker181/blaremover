-- Turns findings into groups, a one-line summary, plain text and a question for an AI.

local Report = {}

-- Most urgent first, with how the summary counts them, and what they mean.
local LABELS = {
	{ name = "Fix this", count = "to fix", meaning = "Looks like something Roblox's written chat rules don't allow." },
	{ name = "Hackable", count = "hackable", meaning = "A cheater could probably abuse this." },
	{ name = "Hidden code", count = "with hidden code", meaning = "Code that is hard to see or loads from somewhere else, which back doors often do." },
	{ name = "Bug", count = "likely to cause bugs", meaning = "Likely to break your game or lose players' progress." },
	{ name = "Check this", count = "to check", meaning = "Might be a problem. You need to look." },
	{ name = "February 2027", count = "to change by February 2027", meaning = "May break when Roblox changes R15 avatars on February 18, 2027." },
	{ name = "May 2027", count = "to change by May 2027", meaning = "Roblox lists it as unsupported in the new chat system." },
}
local MANY = 3
local LINES_AROUND, STEP_LINES_AROUND = 15, 8
local ORDER = {}
for index, label in LABELS do
	ORDER[label.name] = index
end

Report.LABELS = LABELS
function Report.meaning(label: string): string
	return LABELS[ORDER[label]].meaning
end

-- `twin` is more than 1 if something of the same kind and name is in the same place, and comes first.
export type Place = { where: string?, line: number?, twin: number?, target: any, finding: any }
-- `meet` is one line where many of the problems in a group come together.
export type Meet = { where: string, line: number, twin: number?, count: number, target: any }
export type Group = { key: string, label: string, title: string, why: string, todo: string, places: { Place }, meet: Meet? }

-- In a big game, twenty problems can all pass through one function. Fixing it there is far less work.
local function findMeet(places: { Place }): Meet?
	local count: { [string]: Meet } = {}
	local best: Meet? = nil
	for _, place in places do
		local path = place.finding.path
		local step = if path then path[#path] else nil
		-- A line that only explains a problem isn't the place to solve it.
		if step and not step.says then
			local key = `{step.where}|{step.twin}|{step.line}`
			local meet = count[key] or { where = step.where, line = step.line, twin = step.twin, count = 0, target = step.target }
			count[key] = meet
			meet.count += 1
			if meet.count >= MANY and (not best or meet.count > best.count) then
				best = meet
			end
		end
	end
	return best
end

-- A place in words. Two scripts can have the same name in the same place, and then the later ones say which they are.
function Report.placeText(place: any): string
	local text = place.where or "?"
	if place.line then
		text ..= `, line {place.line}`
	end
	return if (place.twin or 1) > 1 then `{text} (number {place.twin} with this name)` else text
end

function Report.meetText(meet: Meet): string
	return `{meet.count} of these meet at {Report.placeText(meet)}. Look there first: one fix there may solve them all.`
end

-- Problems with the same reason and the same advice belong together.
function Report.groupKey(finding): string
	return finding.rule .. finding.why .. finding.todo
end

-- Most urgent kinds first, and what is new first in each kind.
function Report.group(findings): { Group }
	local groups: { Group } = {}
	local byKey: { [string]: Group } = {}
	for _, finding in findings do
		local key = Report.groupKey(finding)
		local group = byKey[key]
		if not group then
			group = { key = key, label = finding.label, title = finding.title, why = finding.why, todo = finding.todo, places = {}, meet = nil }
			byKey[key] = group
			table.insert(groups, group)
		end
		table.insert(group.places, { where = finding.where, line = finding.line, twin = finding.twin, target = finding.target, finding = finding })
	end
	local position = {}
	for index, group in groups do
		position[group] = index
		local new, old = {}, {}
		for _, place in group.places do
			table.insert(if place.finding.new then new else old, place)
		end
		group.places = table.move(old, 1, #old, #new + 1, new)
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
	local key = `{finding.rule}|{finding.where or ""}|{finding.code or ""}`
	-- Without this, ignoring a problem in one script would also hide it in another one with the same name.
	return if (finding.twin or 1) > 1 then `{key}|#{finding.twin}` else key
end

-- Which findings to show. `text` is looked for in everything a person can read about a finding. `labels` and
-- `label` both have to fit, if they are there. `only` is one script.
export type Filter = { text: string, label: string?, labels: { string }?, inside: { Instance }?, only: Instance?, new: boolean, fixable: boolean? }

-- Searches that are always there.
Report.PRESETS = {
	{ name = "Security", text = "", labels = { "Hackable", "Hidden code" }, new = false, fixable = false },
	{ name = "Roblox rules", text = "", labels = { "Fix this", "Check this", "February 2027", "May 2027" }, new = false, fixable = false },
	{ name = "Broken things", text = "", labels = { "Bug" }, new = false, fixable = false },
}

-- "door -shop "wait for"" has three parts. A part with a minus must not be there. Quotes keep words together.
local lastSearch, lastParts = "", {} :: { { text: string, isOut: boolean } }
local function readSearch(text: string): { { text: string, isOut: boolean } }
	if text == lastSearch then
		return lastParts -- The same search is used for every finding.
	end
	local parts, at = {}, 1
	while true do
		local start = string.find(text, "%S", at)
		if not start then
			break
		end
		at = start
		local isOut = string.sub(text, at, at) == "-"
		if isOut then
			at += 1
		end
		local part
		if string.sub(text, at, at) == '"' then
			local close = string.find(text, '"', at + 1, true) or #text + 1
			part = string.sub(text, at + 1, close - 1)
			at = close + 1
		else
			part = string.match(text, "^%S*", at) or ""
			at += #part
		end
		if part ~= "" then
			table.insert(parts, { text = string.lower(part), isOut = isOut })
		end
	end
	lastSearch, lastParts = text, parts
	return parts
end

function Report.matches(finding, filter: Filter): boolean
	if filter.label and finding.label ~= filter.label then
		return false
	end
	if filter.labels and #filter.labels > 0 and not table.find(filter.labels, finding.label) then
		return false
	end
	if (filter.new and not finding.new) or (filter.fixable and not finding.fixable) or (filter.only and finding.target ~= filter.only) then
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
	local parts = readSearch(filter.text)
	if #parts == 0 then
		return true
	end
	-- Every part has to be somewhere, in any order.
	local all = string.lower(table.concat({ finding.title, finding.why, finding.label, finding.where or "", finding.code or "", finding.note or "" }, "\n"))
	for _, part in parts do
		if (string.find(all, part.text, 1, true) ~= nil) == part.isOut then
			return false
		end
	end
	return true
end

-- What to do first, when there is more than one problem. `place` can be opened, `fixable` means all that have a fix.
export type Advice = { text: string, place: Place?, fixable: boolean? }
function Report.advice(findings): Advice?
	if #findings < 2 then
		return nil
	end
	local function start(finding, why: string): Advice
		local place = { where = finding.where, line = finding.line, twin = finding.twin, target = finding.target, finding = finding }
		return { text = `Start here: {Report.placeText(place)}. {why}`, place = place }
	end
	local fixable = 0
	for _, finding in findings do
		if finding.rule == "broken-script" then
			return start(finding, "Nothing in this script runs until this is fixed.")
		end
		fixable += if finding.fixable then 1 else 0
	end
	local groups = Report.group(findings)
	for _, group in groups do
		if group.label == "Hidden code" then
			return start(group.places[1].finding, "Hidden code can change everything else, so look at it first.")
		end
	end
	if fixable > 1 then
		return { text = `Start here: {fixable} problems can be fixed for you.`, fixable = true }
	end
	for _, group in groups do
		if group.meet then
			local meet = group.meet
			return { text = `Start here: {Report.placeText(meet)}. {meet.count} problems meet there, so one fix may solve them all.`, place = { where = meet.where, line = meet.line, twin = meet.twin, target = meet.target, finding = group.places[1].finding } }
		end
	end
	return start(groups[1].places[1].finding, groups[1].title .. ".")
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

-- How many problems there are, in a few words.
function Report.headline(findings): string
	return if #findings == 0 then "No problems found" else `{#findings} {if #findings == 1 then "problem" else "problems"}`
end

local function checked(scripts: number): string
	return `Checked {scripts} {if scripts == 1 then "script" else "scripts"}. `
end
local function notRead(unread: number): string
	return if unread > 0 then ` {unread} {if unread == 1 then "script" else "scripts"} couldn't be read.` else ""
end

-- What was checked. The window shows how many problems of each kind there are on its buttons.
function Report.coverage(findings, scripts: number, unread: number): string
	return if #findings == 0 then Report.summary(findings, scripts, unread) else checked(scripts) .. string.gsub(notRead(unread), "^ ", "")
end

function Report.summary(findings, scripts: number, unread: number): string
	local text = checked(scripts)
	if #findings == 0 then
		text ..= "Nothing found by these checks. That doesn't mean Roblox will agree."
	else
		local parts = {}
		for _, entry in Report.count(findings) do
			table.insert(parts, `{entry.count} {LABELS[ORDER[entry.label]].count}`)
		end
		text ..= table.concat(parts, ", ") .. "."
	end
	return text .. notRead(unread)
end

-- A step is either a place that the problem passes through, or a line of the same script that says why it is there.
function Report.stepText(step): string
	return if step.says then `because of line {step.line}: {step.says}` else "then " .. Report.placeText(step)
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
	local way, reasons = "", ""
	for index, step in finding.path or {} do
		if step.says then
			reasons ..= `\n- line {step.line}, \`{step.code}\`: {step.says}`
		end
		local text = if index > 1 and not step.says then sourceOf(step) else nil
		if text then
			way ..= `\n\nThen it goes to {Report.placeText(step)}:\n{step.code}\n{excerpt(text, step.line, STEP_LINES_AROUND)}`
		end
	end
	return table.concat({
		"I'm making a Roblox game and I'm a beginner. A checker found a possible problem in my code.",
		"",
		`Script: {Report.placeText({ where = finding.where, line = line, twin = finding.twin })}`,
		`Problem: {finding.title}` .. (if finding.note then ` ({finding.note})` else ""),
		finding.why .. (if reasons ~= "" then "\nWhy the checker thinks so:" .. reasons else ""),
		`Suggested fix: {finding.todo}`,
		"",
		excerpt(source, line, LINES_AROUND) .. way,
		"",
		"Explain the cause before changing anything. If this isn't really a problem, tell me why.",
		"If it is, show me the smallest change that fixes it, and tell me how to test it in Studio.",
	}, "\n")
end

return Report
