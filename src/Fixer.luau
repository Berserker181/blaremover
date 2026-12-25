-- Applies a finding's fix to a copy of the script's text. It never touches the game itself.

local Checker = require("./Checker")

local Fixer = {}

local LINES_AROUND, STEP_LINES_AROUND = 15, 8

local function countRule(findings, rule: string): number
	local count = 0
	for _, finding in findings do
		count += if finding.rule == rule then 1 else 0
	end
	return count
end

-- Returns the fixed script, or nil if the script changed since the check or the fix didn't work.
function Fixer.apply(source: string, finding: Checker.Finding, context): string?
	local edits = finding.edits
	if not edits or finding.source ~= source then
		return nil
	end
	local ordered = table.clone(edits)
	table.sort(ordered, function(a, b)
		return a.first > b.first
	end)
	local fixed = source
	for _, edit in ordered do
		fixed = string.sub(fixed, 1, edit.first - 1) .. edit.text .. string.sub(fixed, edit.last + 1)
	end
	-- Check the result: the problem must be gone, and nothing new may appear.
	local before, after = Checker.checkScript(source, context, finding.module), Checker.checkScript(fixed, context, finding.module)
	if countRule(after, finding.rule) >= countRule(before, finding.rule) or #after >= #before then
		return nil
	end
	return fixed
end

function Fixer.preview(finding: Checker.Finding): string
	local parts = {}
	for _, edit in finding.edits or {} do
		local text = string.match(edit.text, "^%s*(.-)%s*$") :: string
		if edit.old ~= "" then
			table.insert(parts, `Line {edit.line}: change this\n{edit.old}\nto this\n{text}`)
		else
			table.insert(parts, `Line {edit.line}: add this\n{text}`)
		end
	end
	return table.concat(parts, "\n\n")
end

local function excerpt(source: string, line: number, around: number): string
	local lines = string.split(source, "\n")
	local first, last = math.max(1, line - around), math.min(#lines, line + around)
	return `Lines {first} to {last}:\n\`\`\`lua\n{table.concat(lines, "\n", first, last)}\n\`\`\``
end

function Fixer.askAI(source: string, finding: Checker.Finding): string
	local line = finding.line or 1
	-- The AI can only judge a problem that travels if it sees every script on the way.
	local way = ""
	for index, step in finding.path or {} do
		if index > 1 then
			way ..= `\n\nThen it goes to {step.where}, line {step.line}:\n{step.code}\n{excerpt(step.source, step.line, STEP_LINES_AROUND)}`
		end
	end
	return table.concat({
		"I'm making a Roblox game and I'm a beginner. A checker found a possible problem in my code.",
		"",
		`Script: {finding.where or "?"}, line {line}`,
		`Problem: {finding.title}`,
		finding.why,
		`Suggested fix: {finding.todo}`,
		"",
		excerpt(source, line, LINES_AROUND) .. way,
		"",
		"Explain the cause before changing anything. If this isn't really a problem, tell me why.",
		"If it is, show me the smallest change that fixes it, and tell me how to test it in Studio.",
	}, "\n")
end

return Fixer
