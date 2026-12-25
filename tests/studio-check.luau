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
			check("scan", true, status.Text)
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
				if finding.edits then
					local source = readSource(finding.target) :: string
					local fixed = Fixer.apply(source, finding, current.context)
					check("makes a fix", fixed ~= nil, finding.rule)
					check("writes the fix", replaceSource(finding.target, source, fixed :: string))
					check("the script really changed", readSource(finding.target) == fixed)
					refresh(finding.target, fixed :: string, "Fixed.")
					check("refreshes the list", string.find(status.Text, "^Fixed.") ~= nil, status.Text)
					check("puts it back", replaceSource(finding.target, fixed :: string, source) and readSource(finding.target) == source)
					refresh(finding.target, source, "Undone.")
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
		step("report", function()
			check("report", #Report.toText(current.findings, current.scripts, current.unread) > 200)
		end)
		print(`CRC DONE {failures} failed`)
	end)
end
