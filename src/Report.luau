-- Turns findings into groups, a one-line summary and plain text.

local Report = {}

local Rules = require("./Rules")

local MANY = 3
local ORDER = {}
for index, label in Rules.labels do
	ORDER[label.name] = index
end

export type Place = { where: string?, line: number?, target: any, finding: any }
-- `meet` is one line where many of the problems in a group come together.
export type Meet = { where: string, line: number, count: number, target: any }
export type Group = { label: string, title: string, why: string, todo: string, places: { Place }, meet: Meet? }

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
			group = { label = finding.label, title = finding.title, why = finding.why, todo = finding.todo, places = {}, meet = nil }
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

function Report.summary(findings, scripts: number, unread: number): string
	local count = {}
	for _, finding in findings do
		count[finding.label] = (count[finding.label] or 0) + 1
	end
	local text = `Checked {scripts} {if scripts == 1 then "script" else "scripts"}. `
	if #findings == 0 then
		text ..= "Nothing found by these checks. That doesn't mean Roblox will agree."
	else
		local parts = {}
		for _, label in Rules.labels do
			if count[label.name] then
				table.insert(parts, `{count[label.name]} {label.count}`)
			end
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
			if place.finding.code then
				table.insert(lines, "    " .. place.finding.code)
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

return Report
