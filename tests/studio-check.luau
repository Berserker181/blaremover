-- Added after the plugin by tests/studio-test.mjs. Runs in the real Studio, only in the test place,
-- and prints what it finds, because a script can't press a plugin's buttons for us.
local marker = game:GetService("ServerStorage"):FindFirstChild("ChatRuleCheckerSelfTest")
if marker then
	task.spawn(function()
		local failures = 0
		local function check(name: string, ok: boolean, detail: any?)
			failures += if ok then 0 else 1
			print(`CRC {if ok then "PASS" else "FAIL"} {name}{if detail ~= nil then ": " .. tostring(detail) else ""}`)
		end
		local function step(name: string, body: () -> ())
			local ok, problem = pcall(body)
			if not ok then
				check(name, false, problem)
			end
		end
		local function onScreen(text: string): any
			for _, object in widget:GetDescendants() do
				if (object:IsA("TextLabel") or object:IsA("TextButton") or object:IsA("TextBox")) and string.find(object.Text, text, 1, true) then
					return object
				end
			end
			return nil
		end
		task.wait(3)
		widget.Enabled = true
		task.wait(1)

		step("scan", function()
			local before = os.clock()
			scan()
			showResults()
			check("scan", current.scripts > 0, status.Text)
			print(`CRC INFO took {math.round((os.clock() - before) * 1000)}ms`)
		end)
		task.wait(1)
		step("results are on screen", function()
			for _, finding in current.findings do
				local way = {}
				for _, place in finding.path or {} do
					table.insert(way, `{place.where}:{place.line}`)
				end
				print(`CRC FOUND {finding.rule} {finding.where}:{finding.line} {table.concat(way, " > ")}`)
			end
			local texts, squeezed = 0, 0
			for _, object in results:GetDescendants() do
				if (object:IsA("TextLabel") or object:IsA("TextButton")) and object.Visible then
					texts += 1
					if object.AbsoluteSize.Y < object.TextBounds.Y - 1 or object.AbsoluteSize.X < 20 then
						squeezed += 1
						print(`CRC SQUEEZED "{object.Text}" {tostring(object.AbsoluteSize)} needs {tostring(object.TextBounds)}`)
					end
				end
			end
			check("results are on screen", texts > 10 and squeezed == 0, `{texts} texts, {squeezed} cut off, page is {page.AbsoluteCanvasSize.Y} tall`)
			check("the way through scripts is on screen", onScreen("then ") ~= nil)
		end)
		step("opens a script at the right line", function()
			local place
			for _, finding in current.findings do
				if finding.path then
					place = finding.path[#finding.path]
				end
			end
			status.Text = "ready"
			openPlace({ target = place.target, line = place.line })
			task.wait(2)
			local document = ScriptEditorService:FindScriptDocument(place.target)
			local line = if document then document:GetSelectionStart() else -1
			check("opens a script at the right line", document ~= nil and line == place.line and status.Text == "ready", `wanted line {place.line}, cursor on {line}, {status.Text}`)
		end)
		step("fixes and undoes", function()
			for _, finding in current.findings do
				if finding.fix then
					local target, rule = finding.target, finding.rule
					local source = readSource(target) :: string
					local count = #current.findings
					local fixed = Program.fix(current.check, finding.id)
					check("makes a fix", fixed ~= nil, rule)
					check("writes the fix", change(target, source, fixed :: string))
					check("the script really changed", readSource(target) == fixed)
					check("the problem is gone", #current.findings == count - 1, `{count} before, {#current.findings} after`)
					check("puts it back", change(target, fixed :: string, source) and readSource(target) == source)
					check("the problem is back", #current.findings == count)
					showResults()
					return
				end
			end
			check("fixes and undoes", false, "no finding with a fix")
		end)
		step("remembers what is ignored", function()
			plugin:SetSetting("ChatRuleChecker_SelfTest", { ["a|b"] = true })
			local kept = plugin:GetSetting("ChatRuleChecker_SelfTest")
			plugin:SetSetting("ChatRuleChecker_SelfTest", nil)
			check("remembers what is ignored", type(kept) == "table" and kept["a|b"] == true)
		end)
		step("sends as much as Studio allows", function()
			local text = string.rep("-- a comment that fills the script\n", 25_000)
			local scripts = {}
			for id = 1, 12 do
				scripts[id] = { id = id, name = "Big" .. id, path = "Big" .. id, source = text }
			end
			local before = os.clock()
			local refused = Program.send(Program.start(), scripts)
			check("sends as much as Studio allows", #refused == 0, `{#text * #scripts // 1024} KB in {math.round((os.clock() - before) * 1000)}ms`)
		end)
		step("report", function()
			check("report", #Report.toText(current.findings, current.scripts, current.unread) > 200)
		end)
		print(`CRC DONE {failures} failed`)
	end)
end
