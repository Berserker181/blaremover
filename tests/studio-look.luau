-- Added after the plugin by tests/studio-test.mjs. Runs in the real Studio, only in the look place: presses the
-- buttons of the window, measures its texts, and stops at each state so that tests/studio-look.mjs can take a picture.
local lookMarker = game:GetService("ServerStorage"):FindFirstChild("ChatRuleCheckerLookPlace")
if lookMarker and not RunService:IsRunning() then
	task.spawn(function()
		local failures, passes = 0, 0
		local function report(name: string, ok: boolean, detail: any?)
			if ok then passes += 1 else failures += 1 end
			print(`CRC {if ok then "PASS" else "FAIL"} {name}{if detail ~= nil then ": " .. tostring(detail) else ""}`)
		end
		-- The panel in a frame, which can have the size of any dock.
		local stage = Instance.new("Frame")
		local function resize(width: number, height: number)
			stage.Size = UDim2.fromOffset(width, height)
			task.wait(0.5)
		end
		local function isShown(object: any): boolean
			local at = object
			while at and at ~= widget do
				if at:IsA("GuiObject") and not at.Visible then return false end
				at = at.Parent
			end
			return at ~= nil
		end
		local function find(text: string): any
			local part = nil
			for _, object: any in widget:GetDescendants() do
				if not (object:IsA("TextLabel") or object:IsA("TextButton")) or not isShown(object) then continue end
				if object.Text == text then return object end
				if not part and string.find(object.Text, text, 1, true) then part = object end
			end
			return part
		end
		local function target(text: string): any
			local at = find(text) or error("not on screen: " .. text, 0)
			while at and not lookPressable[at] do at = at.Parent end
			return at or error("not a button: " .. text, 0)
		end
		local function press(text: string)
			for _, work in table.clone(lookPressable[target(text)]) do task.spawn(work) end
			task.wait(0.5)
			while busy do task.wait(0.1) end
			task.wait(0.5)
		end
		local function colorBehind(object: any): Color3
			local at = object
			while at and at:IsA("GuiObject") do
				if at.BackgroundTransparency < 0.1 then return at.BackgroundColor3 end
				at = at.Parent
			end
			error("nothing behind " .. object.Text)
		end
		-- Every text has the room that it needs, stays inside the window, and can be read.
		local function measure(name: string)
			local problems, count, least = {}, 0, 21
			local room = stage.AbsoluteSize
			for _, object: any in widget:GetDescendants() do
				if not (object:IsA("TextLabel") or object:IsA("TextButton") or object:IsA("TextBox")) or object.Text == "" or not isShown(object) then continue end
				count += 1
				local size, needs, at = object.AbsoluteSize, object.TextBounds, object.AbsolutePosition
				if size.Y < needs.Y - 1 or size.X < needs.X - 1 or (object.TextWrapped and not object.TextFits) then
					table.insert(problems, `"{string.sub(object.Text, 1, 40)}" has {size}, needs {needs}, fits: {object.TextFits}`)
				end
				if at.X < -1 or at.X + size.X > room.X + 1 then
					table.insert(problems, `"{string.sub(object.Text, 1, 40)}" from {at.X} to {at.X + size.X} of {room.X}`)
				end
				local contrast = LookModule.contrast(object.TextColor3, colorBehind(object))
				least = math.min(least, contrast)
				if contrast < 4.5 then
					table.insert(problems, string.format('"%s" has contrast %.2f', string.sub(object.Text, 1, 40), contrast))
				end
			end
			report("looks right: " .. name, #problems == 0 and count > 5, string.format("%d texts, least contrast %.2f, width %d %s", count, least, room.X, table.concat(problems, " | ")))
		end
		local function picture(name: string)
			task.wait(0.7)
			local ok, problem = pcall(measure, name)
			if not ok then report("looks right: " .. name, false, problem) end
			print("CRC LOOK " .. name)
			task.wait(4)
		end
		local function step(name: string, body: () -> ())
			local ok, problem = pcall(body)
			if not ok then report(name, false, problem) end
		end

		task.wait(3)
		widget.Enabled = true
		for name, value in { textSize = "Normal", tips = true, motion = true, filters = false } do settingsStore:set(name, value) end
		window.applySettings()
		stage.BorderSizePixel = 0
		stage.BackgroundTransparency = 1
		for _, part in widget:GetChildren() do
			if part:IsA("GuiObject") then part.Parent = stage end
		end
		stage.Parent = widget
		-- Tells who scrolled: the test never does, but a person's mouse can be over the window.
		for _, frame: any in widget:GetDescendants() do
			if not frame:IsA("ScrollingFrame") then continue end
			local wheel = 0
			frame.InputChanged:Connect(function(input)
				if input.UserInputType == Enum.UserInputType.MouseWheel then wheel = os.clock() end
			end)
			frame:GetPropertyChangedSignal("CanvasPosition"):Connect(function()
				print(`CRC SCROLL to {math.round(frame.CanvasPosition.Y)}, canvas {frame.CanvasSize.Y.Offset}, window {math.round(frame.AbsoluteSize.Y)}, mouse wheel: {os.clock() - wheel < 1}`)
			end)
		end
		resize(380, 680)
		task.wait(1)
		local themes = {}
		for _, theme: any in settings().Studio:GetAvailableThemes() do
			themes[theme.Name] = theme
			local colors = {}
			for _, color in { "MainBackground", "MainText", "InputFieldBackground", "DimmedText", "LinkText", "DialogMainButton", "DialogMainButtonText" } do
				local c = theme:GetColor((Enum.StudioStyleGuideColor :: any)[color])
				table.insert(colors, string.format("%s = %d, %d, %d", color, math.round(c.R * 255), math.round(c.G * 255), math.round(c.B * 255)))
			end
			print(`CRC COLORS {theme.Name}: {table.concat(colors, "; ")}`)
		end
		for _, name in { "Dark", "Light" } do
			step(name, function()
				setLookTheme(assert(themes[name], "no such theme"))
				picture(name .. " start")
				press("Check my game")
				report("the check worked", #session.findings > 3, #session.findings)
				picture(name .. " problems")
				for _, work in lookHoverable[target("Can be fixed")] do task.spawn(work) end
				picture(name .. " tip")
				press("Fix it")
				picture(name .. " preview")
				press("Cancel")
				press("More filters")
				press("Security")
				picture(name .. " filters")
				press("Show everything")
				press("Fewer filters")
				press("Fix all ")
				picture(name .. " question")
				press("Cancel")
				press("Ignore")
				picture(name .. " message")
				press("Undo")
				press("Settings")
				picture(name .. " settings")
				press("Help")
				picture(name .. " help")
				press("Problems")
				window.setBusy(true, 0.4, "Checking... 4 of 10 scripts sent")
				picture(name .. " busy")
				window.setBusy(false)
				window.say(Program.NOT_RUNNING, "error", { text = "Try again", onClick = check })
				picture(name .. " error")
				window.hush()
			end)
		end
		step("other sizes", function()
			press("Settings")
			press("Extra large")
			press("Problems")
			window.goToTop()
			picture("Light extra large")
			press("Help")
			picture("Light extra large help")
			press("Settings")
			press("Normal")
			press("Problems")
			-- A list that changes while another page is open.
			press("Settings")
			show()
			press("Problems")
			window.goToTop()
			picture("Light changed behind settings")
			resize(720, 680)
			picture("Light wide")
			setLookTheme(themes.Dark)
			-- What Studio gave the panel at first on a computer with other plugins.
			resize(174, 224)
			picture("Dark tiny")
			press("Ignore all ")
			picture("Dark tiny question")
			press("Cancel")
			window.say(Program.NOT_RUNNING, "error", { text = "Try again", onClick = check })
			picture("Dark tiny error")
			window.hush()
			resize(280, 680)
			picture("Dark narrow")
		end)
		-- What the person had before stays theirs: the test has its own settings.
		print(`CRC DONE {passes} passed, {failures} failed`)
	end)
end
