-- Talks to the checker program (sharp-luau), which runs next to Studio on the same computer.
-- It says what it needs and what it answers in sharp-luau/src/server.rs.

local HttpService = game:GetService("HttpService")

local Program = {}

-- Studio refuses the address written as numbers.
local ADDRESS = "http://localhost:34910"
local PROTOCOL = 1
-- Studio refuses requests over 1 MB. Quotes and line ends take twice the space once they're packed.
local LARGEST_REQUEST, USUAL_BATCH = 1_000_000, 400_000

Program.NOT_RUNNING = "The checker program isn't running. Open ChatRuleChecker, the program you downloaded, then press Check my game again. If Studio asks whether this plugin may use localhost, allow it: that is your own computer."

export type Script = { id: number, name: string, path: string, source: string }
export type Item = { rule: string, where: string }

-- Sends one request. Stops with an error in plain words if there is no good answer.
local function ask(path: string, body: string): any
	local ok, response = pcall(function()
		return HttpService:RequestAsync({
			Url = ADDRESS .. path,
			Method = "POST",
			Headers = { ["Content-Type"] = "application/json", ["X-Sharp-Luau"] = "1" },
			Body = body,
		})
	end)
	if not ok then
		local problem = tostring(response)
		error(if string.find(problem, "ConnectFail", 1, true) then Program.NOT_RUNNING else `{Program.NOT_RUNNING} (Studio said: {problem})`, 0)
	end
	local read, answer = pcall(function()
		return HttpService:JSONDecode(response.Body)
	end)
	if not read or type(answer) ~= "table" then
		error("Something else than the checker program answered. Is another program using port 34910?", 0)
	end
	if not response.Success then
		error(tostring(answer.error), 0)
	end
	return answer
end

-- Only valid text can be sent. Old scripts sometimes hold other bytes, mostly in comments.
function Program.clean(text: string): string
	return if utf8.len(text) then text else (string.gsub(text, "[\128-\255]", "?"))
end

function Program.start(): string
	return ask("/start", HttpService:JSONEncode({ protocol = PROTOCOL })).check
end

-- Sends scripts in as few requests as possible. Returns the ones that are too large to send.
function Program.send(check: string, scripts: { Script }, progress: ((number) -> ())?): { Script }
	local refused: { Script } = {}
	local function send(batch: { Script })
		local body = HttpService:JSONEncode({ check = check, scripts = batch })
		if #body <= LARGEST_REQUEST then
			ask("/scripts", body)
		elseif #batch == 1 then
			table.insert(refused, batch[1])
		else
			local half = #batch // 2
			send(table.move(batch, 1, half, 1, {}))
			send(table.move(batch, half + 1, #batch, 1, {}))
		end
	end
	local batch: { Script }, size = {}, 0
	for index, item in scripts do
		table.insert(batch, item)
		size += #item.source + 200
		if size >= USUAL_BATCH or index == #scripts then
			send(batch)
			batch, size = {}, 0
			if progress then
				progress(index)
			end
		end
	end
	return refused
end

function Program.check(check: string, numbers: { string }, items: { Item }): { scripts: number, findings: { any } }
	return ask("/check", HttpService:JSONEncode({ check = check, numbers = numbers, items = items }))
end

-- Returns the text of the script with this problem fixed, or nil if that didn't work.
function Program.fix(check: string, finding: number): string?
	return ask("/fix", HttpService:JSONEncode({ check = check, finding = finding })).source
end

return Program
