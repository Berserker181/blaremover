--!optimize 2
-- Chat Rule Checker. Free and open source (MIT OR Apache-2.0). It only changes a script when you press Apply.

local TokenizerModule = (function()
-- Splits Luau source into tokens so the checks never react to comments or to words inside strings.

local Tokenizer = {}

-- `first` and `last` are positions in the source. `joined` marks the parts of an interpolated string.
type Token = { kind: "name" | "string" | "number" | "symbol", value: string, line: number, first: number, last: number, joined: boolean }

local SYMBOLS = { "...", "..=", "//=", "..", "==", "~=", "<=", ">=", "->", "::", "+=", "-=", "*=", "/=", "%=", "^=", "//" }

function Tokenizer.tokenize(source: string): { Token }
	local tokens: { Token } = {}
	local position, line, length = 1, 1, #source
	-- One entry per interpolated string we are inside; counts the braces opened in its code.
	local braces: { number } = {}

	local function add(kind, value: string, atLine: number, first: number, last: number, joined: boolean?)
		table.insert(tokens, { kind = kind, value = value, line = atLine, first = first, last = last, joined = joined or #braces > 0 })
	end
	local function countLines(text: string)
		local _, count = string.gsub(text, "\n", "")
		line += count
	end
	-- Reads a [[long]] or [==[long]==] block starting at `position`, if there is one.
	local function readLong(): string?
		local equals = string.match(source, "^%[(=*)%[", position)
		if not equals then
			return nil
		end
		local first = position + #equals + 2
		local closeStart, closeEnd = string.find(source, "]" .. equals .. "]", first, true)
		local text = string.sub(source, first, (closeStart or length + 1) - 1)
		position = (closeEnd or length) + 1
		countLines(text)
		return text
	end
	-- Reads the text part of an interpolated string, up to its end or the next piece of code.
	local function readInterpolated()
		local first = position
		while position <= length do
			local char = string.sub(source, position, position)
			if char == "\\" then
				position += 2
			elseif char == "`" or char == "{" then
				break
			else
				position += 1
			end
		end
		local text = string.sub(source, first, position - 1)
		if text ~= "" then
			add("string", text, line, first, position - 1, true)
		end
		countLines(text)
		if string.sub(source, position, position) == "{" then
			table.insert(braces, 0)
		end
		position += 1
	end

	while position <= length do
		local char = string.sub(source, position, position)
		if char == "\n" then
			line += 1
			position += 1
		elseif string.find(char, "%s") then
			position += 1
		elseif string.sub(source, position, position + 1) == "--" then
			position += 2
			if not readLong() then
				position = string.find(source, "\n", position, true) or length + 1
			end
		elseif char == '"' or char == "'" then
			local startLine, first = line, position + 1
			position = first
			while position <= length do
				local inner = string.sub(source, position, position)
				if inner == "\\" then
					position += 2
				elseif inner == char or inner == "\n" then
					break
				else
					position += 1
				end
			end
			local text = string.sub(source, first, position - 1)
			countLines(text)
			if string.sub(source, position, position) == char then
				position += 1
			end
			add("string", text, startLine, first - 1, position - 1)
		elseif char == "`" then
			position += 1
			readInterpolated()
		elseif char == "}" and #braces > 0 and braces[#braces] == 0 then
			table.remove(braces)
			position += 1
			readInterpolated()
		elseif string.find(char, "[%a_]") then
			local name = string.match(source, "^[%w_]+", position) :: string
			add("name", name, line, position, position + #name - 1)
			position += #name
		elseif string.find(char, "%d") or string.find(source, "^%.%d", position) then
			local number = string.match(source, "^0[xXbB][%x_]+", position) or string.match(source, "^[%d_]*%.?[%d_]*[eE][+-]?%d+", position)
			-- "1..2" joins two numbers, so only take a dot that is not followed by another dot.
			number = number or string.match(source, "^[%d_]*%.[%d_]+", position) or string.match(source, "^[%d_]+", position)
			local text = number :: string
			add("number", text, line, position, position + #text - 1)
			position += #text
		else
			local startLine, first = line, position
			local long = readLong()
			if long then
				add("string", long, startLine, first, position - 1)
			else
				local symbol = char
				for _, candidate in SYMBOLS do
					if string.sub(source, position, position + #candidate - 1) == candidate then
						symbol = candidate
						break
					end
				end
				if #braces > 0 then
					if symbol == "{" then
						braces[#braces] += 1
					elseif symbol == "}" then
						braces[#braces] -= 1
					end
				end
				add("symbol", symbol, line, position, position + #symbol - 1)
				position += #symbol
			end
		end
	end
	return tokens
end

return Tokenizer
end)()

local RulesModule = (function()
-- The words shown for each finding. Chat rules come from https://create.roblox.com/docs/chat/guidelines
-- and https://devforum.roblox.com/t/4948433 (the May 2027 change).

local Rules = {}

local FIX, HACK, HIDDEN, BUG, CHECK, SOON, LATER = "Fix this", "Hackable", "Hidden code", "Bug", "Check this", "February 2027", "May 2027"

-- Most urgent first. `count` is how the summary line says it.
Rules.labels = {
	{ name = FIX, count = "to fix" },
	{ name = HACK, count = "hackable" },
	{ name = HIDDEN, count = "with hidden code" },
	{ name = BUG, count = "likely to cause bugs" },
	{ name = CHECK, count = "to check" },
	{ name = SOON, count = "to change by February 2027" },
	{ name = LATER, count = "to change by May 2027" },
}

Rules.text = {
	["unfiltered-text"] = {
		label = FIX,
		title = "Player text is shown without a filter",
		why = "Text a player typed reaches other players here, and this code doesn't filter it first. Roblox's rules require a filter.",
		todo = "Run the text through TextService:FilterStringAsync, then show the filtered result. Allow one change per minute for each player. If this is a conversation, use TextChatService instead.",
	},
	["old-chat-system"] = {
		label = FIX,
		title = "The game uses the old chat system",
		why = "Roblox's rules require chat between players to go through TextChatService.",
		todo = "In Explorer, select TextChatService and set ChatVersion to TextChatService. Then test your chat.",
	},
	["client-amount"] = {
		label = HACK,
		title = "The player decides the amount",
		why = "The amount comes from the player's device. A hacker can change it and give themselves any amount they like.",
		todo = "Let the server decide the amount. For example, have the player send the item's name, then look up its price on the server. If the player must send a number, check that it's between sensible limits and that math.isfinite(number) is true.",
	},
	["client-delete"] = {
		label = HACK,
		title = "Players can delete anything in your game",
		why = "The player's device chooses what gets deleted, and nothing here checks that it's theirs. A hacker can use this to wipe your whole map.",
		todo = "Before deleting, check that the object belongs to the player. For example, use IsDescendantOf with that player's own plot.",
	},
	["hidden-code"] = {
		label = HIDDEN,
		title = "Runs code you can't see here",
		why = "This line can load or run code that isn't in your game's scripts. Free models use this to hide back doors. Some admin tools also do it on purpose.",
		todo = "If you didn't add this yourself, or don't know who made it, remove the script or the model it came with. Then test your game.",
	},
	["self-copy"] = {
		label = HIDDEN,
		title = "This script copies itself",
		why = "Roblox viruses spread by copying themselves into other parts of a game. Normal scripts almost never do this.",
		todo = "If you didn't write this, delete the script. Then check again, because copies may be hiding elsewhere.",
	},
	["off-screen-code"] = {
		label = HIDDEN,
		title = "Code pushed out of sight",
		why = "There's a very long empty gap before this code, so you wouldn't see it unless you scrolled a long way. Harmful scripts hide this way.",
		todo = "Scroll across or down to read it. If you didn't write it, remove the script.",
	},
	["scrambled-code"] = {
		label = HIDDEN,
		title = "Scrambled code or text",
		why = "This is written so that people can't read it. Harmful scripts often do this.",
		todo = "If you don't know why it's there, remove the script or the model it came with.",
	},
	["odd-name"] = {
		label = HIDDEN,
		title = "Script with a suspicious name",
		why = "Its name is blank or is one that known Roblox viruses use, which makes it easy to miss.",
		todo = "Open it and read it. If you didn't add it, delete it.",
	},
	["free-item"] = {
		label = HACK,
		title = "Players may be able to take any item",
		why = "The player's device chooses which item to get, and no price or ownership check was found. A hacker can take everything.",
		todo = "On the server, check that the player paid for the item or owns it before giving it.",
	},
	["client-hit"] = {
		label = HACK,
		title = "Players may be able to hit anyone, anywhere",
		why = "The player's device chooses who gets hurt, and no distance check was found. A hacker can hit everyone in the server at once.",
		todo = "On the server, check that the target is close enough and that the player isn't attacking too fast.",
	},
	["client-kick"] = {
		label = HACK,
		title = "Any player may be able to kick others",
		why = "The player's device chooses who gets removed, and no admin check was found.",
		todo = "On the server, check that the player is an admin before kicking or banning anyone.",
	},
	["wrong-receipt"] = {
		label = HACK,
		title = "Paid items are given out in the wrong place",
		why = "Hackers can fake PromptProductPurchaseFinished and get paid items for free. Real buyers can also miss out if they leave.",
		todo = "Give paid items in MarketplaceService.ProcessReceipt instead.",
	},
	["missing-function"] = {
		label = BUG,
		title = "Calls a function that doesn't exist",
		why = "The other script has no function with this name, so this line stops the script with an error.",
		todo = "Check the spelling, or add the function to the other script.",
	},
	["wrong-call"] = {
		label = BUG,
		title = "Mixes up \".\" and \":\"",
		why = "The function was written for the other one, so every value lands in the wrong place. The script may stop with an error or do the wrong thing.",
		todo = "Call it the same way it was written.",
	},
	["load-loop"] = {
		label = BUG,
		title = "These scripts wait for each other to load",
		why = "Each one needs the next before it can finish loading, and it goes round in a circle. Roblox stops them with an error.",
		todo = "Move one of the require lines inside the function that uses it, so it loads later.",
	},
	["unheard-remote"] = {
		label = BUG,
		title = "Nothing listens to this message",
		why = "This sends a message to the server, but no script was found that receives it, so nothing will happen.",
		todo = "Check the remote's name, or add OnServerEvent (or OnServerInvoke) for it in a server Script.",
	},
	["player-sent-twice"] = {
		label = BUG,
		title = "The player is sent twice",
		why = "Roblox already tells the server which player sent a message. Sending the player too pushes every other value into the wrong place.",
		todo = "Leave the player out of FireServer or InvokeServer.",
	},
	["unprotected-save"] = {
		label = BUG,
		title = "Saving or loading can stop this script",
		why = "Roblox's save system sometimes fails. Without pcall, one failure stops the rest of this code, and players can lose progress.",
		todo = "Put the call inside pcall and check whether it worked. If loading failed, don't save over the player's old data.",
	},
	["ignored-load-error"] = {
		label = BUG,
		title = "A failed load looks like a new player",
		why = "This code never checks whether loading worked. If Roblox's save system fails, the player starts from zero, and saving then wipes their real progress.",
		todo = "Check the first value pcall gives you. If it's false, try again or kick the player, and don't save their data.",
	},
	["no-shutdown-save"] = {
		label = BUG,
		title = "Progress may be lost when a server closes",
		why = "Players' data is saved when they leave, but nothing was found that saves it when the whole server shuts down.",
		todo = "Use game:BindToClose to save every player's data before the server closes.",
	},
	["client-stats"] = {
		label = BUG,
		title = "Only this player will see the change",
		why = "This changes a player's stats on their own device. The server and other players won't see it, and it won't be saved.",
		todo = "Change stats in a Script on the server instead.",
	},
	["stacking-loop"] = {
		label = BUG,
		title = "Starts a new loop every time",
		why = "Each time a player joins or respawns, another copy of this loop starts and the old ones keep running. The game gets slower and slower.",
		todo = "Keep the connection in a variable, and call Disconnect on it when the character or player is gone.",
	},
	["invoke-client"] = {
		label = BUG,
		title = "The server can get stuck waiting",
		why = "InvokeClient waits for the player's device to answer. A hacker can never answer, and if the player leaves you get an error.",
		todo = "Use a RemoteEvent instead: send with FireClient, and let the player's device send its answer back.",
	},
	["blank-filter"] = {
		label = BUG,
		title = "This text filter now returns nothing",
		why = "Roblox turned off GetChatForUserAsync. It returns empty text, so players see a blank sign or name.",
		todo = "Use GetNonChatStringForUserAsync for text one player sees, or GetNonChatStringForBroadcastAsync for text everyone sees.",
	},
	["freezing-loop"] = {
		label = BUG,
		title = "Loop that never pauses",
		why = "This loop runs forever and no pause was found in it, so it can freeze the game or be stopped by Roblox.",
		todo = "Add task.wait() inside the loop.",
	},
	["no-minute-limit"] = {
		label = CHECK,
		title = "No one-minute limit found",
		why = "Signs, pet names and other typed text may only change once a minute per player. This code filters the text, but no time limit was found.",
		todo = "Make the server ignore a player's new text until 60 seconds have passed.",
	},
	["short-limit"] = {
		label = CHECK,
		title = "The wait may be shorter than a minute",
		why = "Text that other players can see may only change once a minute per player. This limit looks shorter than 60 seconds.",
		todo = "Set it to 60 seconds or more, if it controls text that players type.",
	},
	["sends-data"] = {
		label = CHECK,
		title = "Sends information outside Roblox",
		why = "This sends data from your game to a website. That's normal for things like your own Discord logs, but harmful scripts use it to steal information.",
		todo = "Check that you know the website it sends to. If you didn't add this, remove it.",
	},
	["old-chat-call"] = {
		label = CHECK,
		title = "Uses an old chat feature",
		why = "Some developers suspect old chat calls lead to takedowns. Roblox hasn't confirmed this.",
		todo = "Replace it with TextChatService: DisplaySystemMessage for announcements, or DisplayBubble for characters that talk.",
	},
	["admin-tool"] = {
		label = CHECK,
		title = "Admin tool that may let people message each other",
		why = "Roblox counts messages between players or admins as chat. Older versions of admin tools may send them outside TextChatService.",
		todo = "Update it to the latest version, and turn off its private message commands if you don't need them.",
	},
	["unread-script"] = {
		label = CHECK,
		title = "This script couldn't be read",
		why = "Studio didn't let the plugin read it, or the check failed on it, so nothing in it was checked.",
		todo = "Open it and look at it yourself. If you can't open it and didn't add it, find out where it came from.",
	},
	["text-box"] = {
		label = CHECK,
		title = "Players can type here",
		why = "If other players can see this text, it needs a filter and a one-minute limit.",
		todo = "Search boxes and codes that only the player sees are fine. For anything else, check where the text goes.",
	},
	["feb-2027"] = {
		label = SOON,
		title = "May break when avatars change",
		why = "On February 18, 2027, all R15 avatars switch from Motor6D joints to AnimationConstraint joints. Code that looks for Motor6D won't find them, and changing C0 or C1 on them gives an error.",
		todo = "Look for AnimationConstraint too, and move joints with Transform instead of C0. R6 avatars and your own saved rigs don't change.",
	},
	["may-2027"] = {
		label = LATER,
		title = "Stops working with the new chat system",
		why = "Roblox lists this as unsupported in the chat system that becomes mandatory in May 2027.",
		todo = "",
	},
}

-- Clearer reasons for "client-amount", by which check is missing.
Rules.amountWhy = {
	object = "The price is read from an item the player sent. A hacker can send a fake item with a price of 0, or a negative price that gives them money.",
	sign = "The amount comes from the player's device, and nothing here stops a negative number. Taking away -1000 coins gives a hacker 1000 coins.",
}

Rules.laterTodo = {
	Text = "Your code won't be able to read messages. Use TextChannelWindow to show chat, or TextChatCommand to react to commands.",
	Translation = "Your code won't be able to read messages. Use TextChannelWindow to show chat.",
	PrefixText = "Roblox plans to replace custom chat tags with role badges in early 2027. Plan to move your tags to those.",
	SendAsync = "For preset phrases, use Quick Words. For chat that players type, use TextChannelWindow.",
	OnIncomingMessage = "Use TextChatCommand for commands and TextChannelWindow for custom chat.",
	Chatted = "Use TextChatCommand to react to commands. It works without reading every message.",
}

return Rules
end)()

local FollowModule = (function()
-- Follows a value from one function to the next, across scripts, stored values and events.
-- Each script leaves behind a small record of what its functions do. This file connects those records.

local Follow = {}

-- `key` names an event ("@PetRenamed") and `shift` how many arguments come before the values it carries.
-- `any` means one function out of a table ("Moves[name].run(...)"), and `options` the functions in that table.
-- `strings` are the arguments written as plain text, because "Data.Set(player, 'motto', x)" stores a motto.
type Call = { name: string, module: string?, receiver: string?, colon: boolean, guess: string?, money: boolean, key: string?, shift: number, line: number, any: boolean?, options: { Call }?, strings: { [number]: string }?, argument: number?, certain: boolean? }
type Step = { file: File, line: number }
-- `through` lists calls the value went through, because one of them may turn out to be a filter. When a call
-- there has an `argument`, the value only survives if that function hands this argument back.
-- `fields` are the parts of a table that end up here: action.name is "name", and "*" means all of it. `cleaned`
-- says which parts were filtered before. `maybe` means that it's only a problem if the value is certainly text.
type End = { need: string, line: number, keyed: boolean, through: { Call }?, maybe: boolean?, fields: { [string]: boolean }? }
type Pass = { call: Call, argument: number, param: number, kind: string, line: number, checks: { [string]: boolean }, through: { Call }?, certain: boolean?, fields: { [string]: boolean }?, cleaned: { [string]: any }? }
-- `keyParam` is set when the key itself is a parameter, as in: profile[key] = value
type Store = { key: string, keyParam: number?, param: number, kind: string, line: number, checks: { [string]: boolean }, through: { Call }?, unsure: boolean?, fields: { [string]: boolean }? }
-- A reader does harm itself, gives the value to another function ("pass"), or returns it ("return" with `key`).
type Reader = { file: File, kind: string, need: string, line: number, through: { Call }?, record: Record?, call: Call?, argument: number?, text: boolean?, certain: boolean?, amount: boolean?, checks: { [string]: boolean }?, key: string? }
-- What a function hands back of the things it was given.
type Back = { text: string?, amount: boolean, done: { [string]: boolean }, stored: { [string]: boolean } }
type Record = {
	name: string?,
	module: string?,
	owner: string?,
	params: { string },
	line: number,
	method: boolean,
	rest: number?,
	own: { [string]: boolean },
	calls: { Call },
	ends: { [string]: { [number]: { End } } },
	passes: { Pass },
	stores: { Store },
	registers: { [number]: boolean }?,
	leakLine: number?,
	stackLine: number?,
	rawLine: number?,
	weak: { [string]: { Call } }?,
	slice: boolean?,
	back: { [number]: Back }?,
	gives: boolean?,
	file: File,
}
type Listener = { record: Record?, call: Call? , file: File }
type File = {
	module: string?,
	where: string?,
	target: any, -- The script itself, so the window can open it.
	source: string,
	lines: { string }?,
	siblings: { [string]: Record },
	requires: { [string]: boolean },
	extends: { [string]: boolean },
	-- Parts of an action that this script filters, and whether it changes or watches a store.
	cleans: { [string]: any },
	reduces: boolean,
	watches: boolean,
	listeners: { [string]: { Listener } },
	readers: { [string]: { Reader } },
	whole: Record?,
	hearsPlayers: boolean,
	limited: boolean,
}
type Context = {
	byName: { [string]: { Record } },
	byModule: { [string]: { [string]: { Record } } },
	files: { [string]: { File } },
	lowerNames: { [string]: string },
	listeners: { [string]: { Listener } },
	readers: { [string]: { Reader } },
	protected: { [string]: boolean },
	handed: { [string]: { { call: Call?, given: Call?, record: Record?, file: File } } },
	safe: { [string]: boolean }?,
	before: { [string]: { Listener } },
	numbers: { [string]: boolean },
	registrars: { [string]: boolean },
	required: { [string]: boolean },
	dispatched: { [string]: boolean },
	dispatchLimited: boolean,
	-- How a command dispatcher checks who may run a command: always, or only if the command has this field.
	dispatchChecked: boolean,
	dispatchField: string?,
	children: { [string]: { File } },
	reducers: { Record },
	cleaned: { [string]: { how: any, file: File } },
	closes: boolean,
	leaves: boolean,
	links: any,
}

-- What each kind of harm needs before it is fine, and how the value travels there.
local TRAVELS_AS = { text = "text", amount = "amount", hit = "pick", item = "pick", kick = "pick", delete = "pick", value = "pick" }
local PROOF = { hit = "close", item = "paid", kick = "admin" }
-- Names too common to connect two scripts that only share a third one.
local COMMON_KEYS = { text = true, name = true, message = true, title = true, value = true, data = true, id = true, state = true, amount = true, count = true, type = true, owner = true, description = true }

function Follow.newContext(): Context
	return {
		byName = {}, byModule = {}, files = {}, lowerNames = {}, listeners = {}, readers = {}, protected = {}, handed = {}, before = {}, numbers = {},
		registrars = {}, required = {}, dispatched = {}, dispatchLimited = false, dispatchChecked = false, dispatchField = nil, children = {}, reducers = {}, cleaned = {}, closes = false, leaves = false,
		links = { modules = {}, patched = {}, heard = {}, hearsAny = false, mentioned = {} },
	}
end

-- "pet" or "currentPet" is most likely an object made by the module called Pet.
local function moduleLike(receiver: string, context: Context): string?
	local exact = context.lowerNames[string.lower(receiver)]
	if exact then
		return exact
	end
	local lastWord = string.match(receiver, "(%u%l+)$")
	return if lastWord then context.lowerNames[string.lower(lastWord)] else nil
end

-- The functions a call could mean, whether we know that for sure, and whether each of them can really run,
-- as with a method that every subclass writes in its own way.
function Follow.candidates(call: Call, file: File, context: Context?): ({ Record }, boolean, boolean?)
	if call.any then
		local all = {}
		for _, option in call.options or {} do
			local records, exact = Follow.candidates(option, file, context)
			table.move(if exact then records else {}, 1, #records, #all + 1, all)
		end
		for name, records in if context and call.module then context.byModule[call.module] or {} else {} do
			for _, record in if name == call.name or call.name == "*" then records else {} do
				if record.owner then
					table.insert(all, record)
				end
			end
		end
		return all, true, true
	end
	local function withOverrides(records: { Record }, base: string?): ({ Record }, boolean, boolean?)
		local children = if base and context then context.children[base] else nil
		if not children or not call.receiver then
			return records, true
		end
		local all = table.clone(records)
		for _, child in children do
			local other = child.siblings[call.name]
			if other and child.module ~= base then
				table.insert(all, other)
			end
		end
		return all, true, #all > #records
	end
	local own = file.siblings[call.name]
	local isSelf = call.receiver == "self" or (call.module ~= nil and call.module == file.module)
	if own and (isSelf or not call.receiver) then
		return withOverrides({ own }, if call.receiver == "self" then file.module else nil)
	end
	if context then
		if call.module then
			local whole = if not call.receiver then context.files[call.module] else nil
			if whole and whole[1].whole then
				return { whole[1].whole }, true
			end
			local exact = context.byModule[call.module] and context.byModule[call.module][call.name]
			if exact then
				return withOverrides(exact, if call.colon then call.module else nil)
			end
		end
		local like = if call.receiver then moduleLike(call.receiver, context) else nil
		local found = if like then context.byModule[like][call.name] else nil
		if found then
			return withOverrides(found, if call.colon then like else nil)
		end
	end
	if own then
		return { own }, true
	end
	return if context then context.byName[call.name] or {} else {}, false
end

-- Facts about functions ------------------------------------------------------------------------

-- Does this function, or anything it calls, have the fact ("filters", "limits", "pauses", "close"...)?
local function hasFact(record: Record, fact: string, context: Context?, exactOnly: boolean, visited: { [Record]: boolean }): boolean
	if record.own[fact] then
		return true
	elseif fact == "filters" and record.leakLine then
		return false -- It can hand back the raw text.
	end
	if visited[record] then
		return false
	end
	visited[record] = true
	for _, call in if record.weak then record.weak[fact] or {} else {} do
		-- "canCast(player)" sounds like a check. If we can read it, only believe what it really does.
		local records, exact = Follow.candidates(call, record.file, context)
		if not exact or #records == 0 then
			return true
		end
	end
	for _, call in record.calls do
		if Follow.callHas(call, fact, record.file, context, exactOnly, visited) then
			return true
		end
	end
	return false
end

function Follow.callHas(call: Call, fact: string, file: File, context: Context?, exactOnly: boolean?, visited: { [Record]: boolean }?): boolean
	local records, exact, isAny = Follow.candidates(call, file, context)
	if exactOnly and not exact then
		return false
	end
	local yes = 0
	for _, record in records do
		if hasFact(record, fact, context, exactOnly == true, visited or {}) then
			yes += 1
		end
	end
	if call.any or isAny and fact ~= "pauses" and fact ~= "waits" then
		return yes > 0 and yes == #records
	elseif fact ~= "filters" then
		return yes > 0
	end
	-- Trust a filter only if every function it could be does filter. Go by the name if we can't tell.
	if #records > 0 and yes == #records then
		return true
	end
	if #records > 0 and (exact or yes == 0) then
		return false
	end
	local name, module = string.lower(call.name), string.lower(call.module or "")
	for _, word in { "filter", "censor", "sanitize" } do
		if string.find(name, word, 1, true) or string.find(module, word, 1, true) then
			return true
		end
	end
	return false
end

function Follow.has(record: Record, fact: string, context: Context?, exactOnly: boolean?): boolean
	return hasFact(record, fact, context, exactOnly == true, {})
end

-- Does the function do what makes this kind of harm fine, such as checking the distance before a hit?
function Follow.proves(record: Record, kind: string, context: Context?): boolean
	return PROOF[kind] ~= nil and Follow.has(record, PROOF[kind], context, true)
end

-- Following values --------------------------------------------------------------------------------

-- Two scripts can only share a stored value if one uses the other, or both use the same third script.
local function related(from: File, to: File, key: string, closely: boolean): boolean
	if string.find(key, "^%(%)") or string.find(key, "^_G%.") or string.find(key, "^&") or (from.reduces and to.watches) then
		return true
	elseif string.find(key, "%.Value$") then
		return not COMMON_KEYS[string.lower(string.sub(key, 1, -7))]
	end
	if (to.module and from.requires[to.module]) or (from.module and to.requires[from.module]) then
		return true
	end
	if closely or COMMON_KEYS[string.lower(key)] or string.find(key, "^%$") or string.find(key, "%[%]$") then
		return false
	end
	for name in from.requires do
		if to.requires[name] then
			return true
		end
	end
	return false
end

-- What a call hands back of the value given as this argument, if we know the function.
function Follow.handsBack(call: Call, argument: number, file: File, context: Context?): Back?
	local records, exact = Follow.candidates(call, file, context)
	local record = records[1]
	return if exact and #records == 1 and record.back then record.back[argument + Follow.shiftOf(call, record)] else nil
end

-- Did the value go through a filter on the way, or through something that only used it to look things up?
local function cleaned(through: { Call }?, file: File, context: Context?, kind: string, need: string?): boolean
	for _, call in through or {} do
		if Follow.callHas(call, "filters", file, context) then
			return true
		elseif call.argument and (kind == "amount" or not call.certain) then
			local back = Follow.handsBack(call, call.argument, file, context)
			if not back or (kind == "amount" and (not back.amount or back.done[need or ""])) or (kind == "text" and not back.text) then
				return true
			end
		end
	end
	return false
end
-- Did a helper on the way treat the value as text?
local function madeText(through: { Call }?, file: File, context: Context?): boolean
	for _, call in through or {} do
		local back = if call.argument then Follow.handsBack(call, call.argument, file, context) else nil
		if back and back.text == "text" then
			return true
		end
	end
	return false
end

-- While `run` looks further, remember that the value is certainly text, not just something the player sent.
local function surely(seen: any, isText: boolean?, run: () -> (string?, { Step }?)): (string?, { Step }?)
	local before = seen.certain
	seen.certain = before or isText
	local need, trail = run()
	seen.certain = before
	return need, trail
end

-- Is every part of the table that ends up here filtered already? `safe` says how each part was filtered.
local function allClean(fields: { [string]: boolean }?, safe: any, file: File, context: Context?): boolean
	if not fields or not safe or not next(fields) then
		return false
	end
	for part in fields do
		local how = safe[part]
		if not how or how ~= true and not cleaned(how, file, context, "text") then
			return false
		end
	end
	return true
end
local function together(first: any, second: any): any
	if not first or not second then
		return first or second
	end
	local all = table.clone(first)
	for part, how in second do
		all[part] = how
	end
	return all
end

-- Does a stored value end in this kind of harm somewhere? Returns what check is missing and the way there.
function Follow.fromStore(store: Store, kind: string, file: File, context: Context?, visited: any?): (string?, { Step }?)
	local seen = visited or {}
	local id = store.key .. "\0" .. kind
	if seen[id] then
		return nil, nil
	end
	seen[id] = true
	local function look(reader: Reader): (string?, { Step }?)
		local step = { file = reader.file, line = reader.line }
		if reader.kind == kind then
			if not store.checks[reader.need] and not cleaned(reader.through, reader.file, context, kind, reader.need) and not (reader.record and Follow.proves(reader.record, kind, context)) then
				return reader.need, { step }
			end
			return nil, nil
		end
		local need, trail = nil, nil
		if reader.kind == "pass" and (kind == "text" and reader.text or kind == "amount" and reader.amount) then
			need, trail = surely(seen, reader.certain or kind == "text" and store.kind == kind and not store.unsure, function()
				return Follow.reaches(reader.call :: Call, reader.argument :: number, kind, reader.file, context, seen)
			end)
			if need and (reader.checks :: any)[need] then
				need = nil
			end
		elseif reader.kind == "return" then
			local moved = table.clone(store)
			moved.key = reader.key :: string
			need, trail = Follow.fromStore(moved, kind, reader.file, context, seen)
		end
		if need and trail and not store.checks[need] and not cleaned(reader.through, reader.file, context, kind, need) then
			table.insert(trail, 1, step)
			return need, trail
		end
		return nil, nil
	end
	for _, reader in file.readers[store.key] or {} do
		local need, trail = look(reader)
		if need then
			return need, trail
		end
	end
	for _, reader in if context then context.readers[store.key] or {} else {} do
		local isSelf = file.module ~= nil and reader.file.module == file.module
		if not isSelf and related(file, reader.file, store.key, TRAVELS_AS[kind] == "pick") then
			local need, trail = look(reader)
			if need then
				return need, trail
			end
		end
	end
	-- hidden.Wanted.Changed:Connect(function(tool) ... end)
	local name = string.match(store.key, "^(.+)%.Value$")
	for _, listener in if name and context then context.listeners[`@{name}.Changed`] or {} else {} do
		if listener.record then
			local need, trail = Follow.paramReaches(listener.record, 1, kind, context, seen, false)
			if need and not store.checks[need] then
				return need, trail
			end
		end
	end
	return nil, nil
end

-- Does the value given as this argument end in this kind of harm? Returns what check is missing and the way there.
function Follow.reaches(call: Call, argument: number, kind: string, file: File, context: Context?, visited: any?): (string?, { Step }?)
	local seen = visited or {}
	-- With `only`, just the functions with these names can do harm: checks.Sell forgets something, so handlers.Sell.
	local function matches(record: Record): boolean
		return seen.only ~= nil and record.name ~= nil and seen.only[record.name] == true
	end
	local function skips(record: Record): boolean
		return seen.only ~= nil and record.name ~= nil and not seen.only[record.name]
	end
	if call.key and argument > call.shift then
		for _, source in { file.listeners, if context then context.listeners else {} } do
			for _, listener in source[call.key] or {} do
				local need, trail
				if listener.record then
					need, trail = Follow.paramReaches(listener.record, argument - call.shift, kind, context, seen, false)
				elseif listener.call then
					need, trail = Follow.reaches(listener.call, argument - call.shift, kind, listener.file, context, seen)
				end
				if need then
					return need, trail
				end
			end
		end
	end
	if context and argument == 1 and string.lower(call.name) == "dispatch" then
		-- An action goes through the middleware, then to every function that changes the store.
		local before = seen.cleaned
		local safe = {}
		for part, item in context.cleaned do
			safe[part] = if item.how == true or cleaned(item.how, item.file, context, "text") then true else nil
		end
		for _, record in context.reducers do
			if skips(record) then
				continue
			end
			seen.cleaned = together(before, safe)
			local need, trail = Follow.paramReaches(record, 2, kind, context, seen, false)
			if need then
				seen.matched = seen.matched or matches(record)
				seen.cleaned = before
				return need, trail
			end
		end
		seen.cleaned = before
	end
	local records, _, isAny = Follow.candidates(call, file, context)
	if #records == 0 and kind == "amount" then
		return call.guess, {}
	end
	local need, trail = nil, nil
	for _, record in records do
		if isAny and skips(record) then
			continue
		end
		local shift = Follow.shiftOf(call, record)
		need, trail = Follow.paramReaches(record, argument + shift, kind, context, seen, call.money, call, shift)
		seen.matched = seen.matched or need ~= nil and matches(record)
		if (need ~= nil) == (isAny == true) then
			break -- One bad function in a table is enough. Otherwise every function it could be must be bad.
		end
	end
	return need, trail
end

-- "a:b(x)" and "a.b(x)" count arguments differently from how the function was written.
function Follow.shiftOf(call: Call, record: Record): number
	return if record.slice then 1 elseif call.colon and not record.method then 1 elseif record.method and call.receiver and not call.colon then -1 else 0
end

function Follow.paramReaches(record: Record, param: number, kind: string, context: Context?, seen: any, money: boolean, call: Call?, shift: number?): (string?, { Step }?)
	if record.rest and param > record.rest then
		param = record.rest
	end
	if Follow.proves(record, kind, context) then
		return nil, nil
	end
	local safe = if kind == "text" then seen.cleaned else nil
	for _, sink in record.ends[kind] and record.ends[kind][param] or {} do
		if allClean(sink.fields, safe, record.file, context) then
			continue
		end
		-- "add(player, key, amount)" only changes money when the caller asks for a money key.
		if (money or not sink.keyed) and (not sink.maybe or seen.certain) and not cleaned(sink.through, record.file, context, kind, sink.need) then
			return sink.need, { { file = record.file, line = sink.line } }
		end
	end
	seen[record] = seen[record] or {}
	local visit = param .. kind
	if seen[record][visit] then
		return nil, nil
	end
	seen[record][visit] = true
	for _, pass in record.passes do
		if pass.param == param and pass.kind == TRAVELS_AS[kind] and not cleaned(pass.through, record.file, context, kind) and not allClean(pass.fields, safe, record.file, context) then
			-- The parts that were filtered stay filtered while the whole table is passed on.
			seen.cleaned = if pass.fields and pass.fields["*"] then together(safe, pass.cleaned) else nil
			local need, trail = surely(seen, pass.certain, function()
				return Follow.reaches(pass.call, pass.argument, kind, record.file, context, seen)
			end)
			seen.cleaned = safe
			if need and trail and not pass.checks[need] and not cleaned(pass.through, record.file, context, kind, need) then
				table.insert(trail, 1, { file = record.file, line = pass.line })
				return need, trail
			end
		end
	end
	for _, store in record.stores do
		if store.param == param and store.kind == TRAVELS_AS[kind] and not allClean(store.fields, safe, record.file, context) and not cleaned(store.through, record.file, context, kind) and (not store.unsure or madeText(store.through, record.file, context)) then
			local named = store
			if store.keyParam then
				-- The caller says where it goes: Data.Set(player, "motto", text)
				local key = if call and call.strings then call.strings[store.keyParam - (shift or 0)] else nil
				if not key then
					continue
				end
				named = table.clone(store)
				named.key = key
			end
			seen.cleaned = nil
			local need, trail = Follow.fromStore(named, kind, record.file, context, seen)
			seen.cleaned = safe
			if need and trail and not cleaned(store.through, record.file, context, kind, need) then
				table.insert(trail, 1, { file = record.file, line = store.line })
				return need, trail
			end
		end
	end
	return nil, nil
end

-- Is the function run inside a pcall somewhere, even if that happens in another script?
function Follow.isProtected(record: Record, context: Context): boolean
	if record.name and context.protected[record.name] then
		return true
	end
	local safe = context.safe
	if not safe then
		local found: { [string]: boolean } = {}
		safe = found
		context.safe = found
		local queue: { Record } = {}
		local function add(other: Record)
			local id = `{other.module}:{other.line}`
			if not found[id] then
				found[id] = true
				table.insert(queue, other)
			end
		end
		local function addCall(call: Call, file: File)
			local records, exact = Follow.candidates(call, file, context)
			for _, other in if exact then records else {} do
				add(other)
			end
		end
		for _, list in context.handed do
			for _, item in list do
				if not item.call or Follow.callHas(item.call, "guards", item.file, context, true) then
					if item.record then
						add(item.record)
					elseif item.given then
						addCall(item.given, item.file)
					end
				end
			end
		end
		while #queue > 0 do
			local current = table.remove(queue) :: Record
			for _, call in current.calls do
				addCall(call, current.file)
			end
		end
	end
	return (safe :: any)[`{record.module}:{record.line}`] == true
end

-- The way from a function to one that has this line, such as the place where it starts a loop.
function Follow.wayTo(record: Record, field: string, context: Context?, visited: { [Record]: boolean }?): { Step }?
	local seen = visited or {}
	if seen[record] then
		return nil
	end
	seen[record] = true
	if (record :: any)[field] then
		return { { file = record.file, line = (record :: any)[field] } }
	end
	for _, call in record.calls do
		local records, exact = Follow.candidates(call, record.file, context)
		if exact and #records == 1 then
			local way = Follow.wayTo(records[1], field, context, seen)
			if way then
				table.insert(way, 1, { file = record.file, line = call.line })
				return way
			end
		end
	end
	return nil
end

-- Removes what we knew about a script, so its new version can take its place.
function Follow.forget(context: Context, file: File)
	local function clean(lists: { [string]: { any } }, isOld: (any) -> boolean)
		for key, list in lists do
			for index = #list, 1, -1 do
				if isOld(list[index]) then
					table.remove(list, index)
				end
			end
			if #list == 0 then
				lists[key] = nil
			end
		end
	end
	local function isOld(item): boolean
		return item == file or item.file == file
	end
	clean(context.byName, isOld)
	clean(context.listeners, isOld)
	clean(context.readers, isOld)
	clean(context.files, isOld)
	clean(context.handed, isOld)
	clean(context.before, isOld)
	clean(context.children, isOld)
	for index = #context.reducers, 1, -1 do
		if context.reducers[index].file == file then
			table.remove(context.reducers, index)
		end
	end
	for part, item in context.cleaned do
		if item.file == file then
			context.cleaned[part] = nil
		end
	end
	if context.byModule._G then
		clean(context.byModule._G, isOld)
	end
	context.safe = nil
	if file.module and context.byModule[file.module] then
		clean(context.byModule[file.module], isOld)
	end
	local known = if file.module then context.links.modules[file.module] else nil
	if known then
		known.count -= 1
		if known.count == 0 then
			context.links.modules[file.module] = nil
		end
	end
end

return Follow
end)()

local AnalysisModule = (function()
-- Reads one script: what each function does, and where the values it is given end up.
-- Follow.luau connects these facts between functions and scripts.

local Tokenizer = TokenizerModule
local Follow = FollowModule

local Analysis = {}

type Call = any
type Record = any
type File = any
type Context = any
type Step = any
type Set = { [string]: boolean }
type Func = { name: string?, owner: string?, method: boolean, params: { string }, types: { string }, first: number, last: number, line: number, literal: boolean, start: number, record: Record }

local TEXT_WORDS = { "text", "message", "msg", "name", "note", "title", "caption", "comment", "bio", "description", "plate", "slogan", "motto", "blurb", "tagline", "headline", "greeting" }
local LIMIT_WORDS = { "cooldown", "ratelimit", "rate_limit", "debounce", "throttle", "islimited", "canpost" }
local CHECK_WORDS = { "valid", "check", "verify", "allow", "clamp", "find", "schema", "owns", "owner" }
local MONEY_WORDS = { "leaderstats", "coin", "cash", "money", "gem", "gold", "diamond", "points", "score", "credits", "currency", "balance", "wins", "kills" }
local WALLET_WORDS = { "wallet", "purse", "bank", "economy" }
local CLOCKS = { clock = true, tick = true, time = true, GetServerTimeNow = true }
local PAUSES = { wait = true, Wait = true, WaitForChild = true, yield = true, InvokeServer = true, InvokeClient = true }
-- Functions whose result is still the player's own text or number.
local KEEPS_TEXT = { tostring = true, format = true, select = true, unpack = true, pack = true, sub = true, gsub = true, upper = true, lower = true, concat = true, pcall = true, split = true, match = true, remove = true, clone = true, pairs = true, ipairs = true, setmetatable = true }
local KEEPS_AMOUNT = { tonumber = true, floor = true, round = true, ceil = true, abs = true, max = true, min = true, select = true, unpack = true, pack = true, setmetatable = true }
-- "request:Get("amount")" gives one part of the request.
local GIVES_PART = { Get = true, get = true, GetField = true, Field = true, field = true, Arg = true, arg = true, GetArg = true, Param = true, param = true, GetParam = true, Read = true, read = true, Require = true, Optional = true }
-- "Money.Add(player, amount)" says what it does even when its script can't be read.
local GIVES = { "^add", "^give", "^award", "^grant", "^increment", "^deposit", "^reward" }
local TAKES = { "^remove", "^take", "^subtract", "^spend", "^withdraw", "^decrement", "^deduct" }
local DELETES = { Destroy = true, ClearAllChildren = true, Remove = true }
-- Calls that show the code checks who an object belongs to.
local OWNER_CALLS = { IsDescendantOf = true, GetAttribute = true, IsAncestorOf = true }
local OWNER_WORDS = { "owner", "owns", "userid", "plot", "belong", "creator", "placedby", "builder", "team" }
-- Names that show a function makes sure an action is allowed. "paid" words only count inside a condition.
local PAID_WORDS = { "owns", "owned", "owner", "inventory", "valid", "check", "bought", "purchas", "unlock", "price", "cost", "allow", "admin", "gamepass", "permission", "free", "starter", "claimed", "level" }
local INSPECTS = { "check", "valid", "verify", "schema", "shape", "matches" }
-- world:Insert(entity, Doomed()) and CollectionService:AddTag(model, "Doomed") mark something for other scripts,
-- which look for the mark with world:Query(Doomed) or CollectionService:GetTagged("Doomed").
local MARKS = { insert = true, add = true, set = true, addtag = true, addcomponent = true, attach = true }
local LOOKS_FOR = { query = true, gettagged = true, view = true, each = true, all = true, getall = true }
local STRONG_PAID = { "own", "bought", "purchas", "unlock", "gamepass", "inventory" }
local PAYS = { "spend", "afford", "charge", "deduct" }
local ADMIN_WORDS = { "admin", "rank", "owner", "permission", "allow", "creator", "moderator", "staff", "group", "whitelist" }
local CLOSE_WORDS = { "magnitude", "raycast", "distance", "range", "near", "close", "overlap", "getparts", "spherecast", "blockcast", "shapecast", "valid", "check" }
-- Fields that every object has, so they say nothing about where a value came from.
local NOT_STORED = { Text = true, Value = true, Name = true, DisplayName = true, Parent = true, Health = true, Size = true, Position = true, CFrame = true, Visible = true, Color = true }
local SHARED = { _G = true, shared = true }
local NOT_DATA = { script = true, game = true, workspace = true, Enum = true, math = true, string = true, table = true, os = true, task = true, Color3 = true, UDim2 = true, UDim = true, Vector3 = true, Vector2 = true, CFrame = true, Instance = true, coroutine = true, utf8 = true, bit32 = true, debug = true }
-- What comes out of these was looked up. It isn't the player's own text any more.
local LOOKS_UP = { FindFirstChild = true, WaitForChild = true, FindFirstChildOfClass = true, FindFirstChildWhichIsA = true, FindFirstAncestor = true, GetAttribute = true, GetPlayerByUserId = true, IsA = true, HasTag = true, GetTagged = true, GetService = true, find = true, rawget = true }
-- Words that only sound like a check. "canBuy(player)" is believed until we can read what it does.
local WEAK_WORDS = { "valid", "check", "allow", "level", "free" }
local GETS_CHILD = { WaitForChild = true, FindFirstChild = true }
local STORE_CALLS = { GetAsync = true, SetAsync = true, UpdateAsync = true, IncrementAsync = true, RemoveAsync = true, GetSortedAsync = true }
local CONNECTS = { Connect = true, Once = true, connect = true, ConnectParallel = true }
local FRAME_EVENTS = { Heartbeat = true, Stepped = true, RenderStepped = true, PreSimulation = true, PostSimulation = true, PreRender = true, PreAnimation = true }
Analysis.FRAME_EVENTS = FRAME_EVENTS
local STARTS_STATEMENT = { ["do"] = true, ["then"] = true, ["else"] = true, [";"] = true }
local NEEDS_MORE = { ["="] = true, [","] = true, ["("] = true, ["return"] = true, ["and"] = true, ["or"] = true, ["{"] = true, ["not"] = true, ["["] = true }
-- Calls that hand over one named thing: folder:WaitForChild("Buy") and Remotes.Get("Buy").
local NAMES_CHILD = { "^get", "^find", "^wait", "remote", "event$" }
local OBJECT_FIELDS = { Name = true, DisplayName = true, UserId = true, ClassName = true }

local function set(words: { string }): { [string]: boolean }
	local result = {}
	for _, word in words do
		result[word] = true
	end
	return result
end
-- Words and symbols that must be followed by a value.
local BEFORE_VALUE = set({ "=", "(", ",", "{", "[", "+", "-", "*", "/", "//", "%", "^", "..", "==", "~=", "<", ">", "<=", ">=", "+=", "-=", "*=", "/=", "//=", "%=", "^=", "..=", "return", "and", "or", "not", "#" })
local NOT_OPERANDS = set({ "then", "else", "elseif", "and", "or", "not", "if", "return", "in", "do", "local", "function" })
local CONTINUES = set({ "then", "else", "elseif", "and", "or" })
local STATEMENT_EDGES = set({ "then", "do", ";", "end", "else", "=", ",", "local", "repeat", "return" })
local CLOSERS = { ["("] = ")", ["["] = "]", ["{"] = "}" }

-- The same names come up thousands of times in a big game, so remember the answers for the lists above.
local remembered: { [any]: { [string]: boolean } } = {}
for _, words in { TEXT_WORDS, LIMIT_WORDS, CHECK_WORDS, MONEY_WORDS, PAID_WORDS, PAYS, ADMIN_WORDS, CLOSE_WORDS, OWNER_WORDS, WEAK_WORDS } do
	remembered[words] = {}
end
local function findWord(name: string, words: { string }): boolean
	local lower = string.lower(name)
	for _, word in words do
		if string.find(lower, word, 1, true) then
			return true
		end
	end
	return false
end
local function hasWord(name: string, words: { string }): boolean
	local answers = remembered[words]
	if not answers then
		return findWord(name, words)
	end
	local answer = answers[name]
	if answer == nil then
		answer = findWord(name, words)
		answers[name] = answer
	end
	return answer
end
Analysis.hasWord = hasWord
Analysis.LIMIT_WORDS = LIMIT_WORDS
local COMMANDERS = { executor = true, speaker = true, caller = true, invoker = true, admin = true }
Analysis.PLAYER_NAMES = { player = true, plr = true, p = true, client = true, sender = true, user = true, ply = true, _ = true, _player = true }

function Analysis.isMoney(name: string): boolean
	return string.lower(name) == "xp" or hasWord(name, MONEY_WORDS)
end

Analysis.newContext = Follow.newContext

-- Leaves out the types in "local a: Type = value :: Type" and "for a: Type in", which say nothing about what
-- the code does. The types of a function's parameters stay, because they tell what a player can send.
local function withoutTypes(all: { Tokenizer.Token }): { Tokenizer.Token }
	local function symbol(index: number): string?
		local token = all[index]
		return if token and token.kind ~= "string" then token.value else nil
	end
	-- First token after the type that starts at `index`.
	local function typeEnd(index: number): number
		while all[index] do
			local value = symbol(index)
			if value == "|" or value == "&" then
				index += 1
				continue
			end
			local opener = if value == "typeof" then index + 1 else index
			if CLOSERS[symbol(opener) or ""] then
				local depth = 0
				repeat
					local inner = symbol(opener) or ""
					depth += if CLOSERS[inner] then 1 elseif inner == ")" or inner == "]" or inner == "}" then -1 else 0
					opener += 1
				until depth == 0 or not all[opener]
				index = opener
			elseif all[index].kind == "symbol" and value ~= "..." then
				return index
			else
				index += 1
				while symbol(index) == "." do
					index += 2
				end
			end
			if symbol(index) == "<" then
				local depth = 0
				repeat
					depth += if symbol(index) == "<" then 1 elseif symbol(index) == ">" then -1 else 0
					index += 1
				until depth == 0 or not all[index]
			end
			while symbol(index) == "?" do
				index += 1
			end
			local after = symbol(index)
			if after == "->" then
				index += 1
			elseif after ~= "|" and after ~= "&" then
				return index
			end
		end
		return index
	end
	local kept: { Tokenizer.Token } = table.create(#all)
	local index, declares = 1, false
	while all[index] do
		local token, value = all[index], symbol(index)
		if value == "::" or (declares and value == ":") then
			index = typeEnd(index + 1)
			continue
		elseif token.kind == "name" and (value == "local" or value == "for") then
			declares = symbol(index + 1) ~= "function"
		elseif declares and value ~= "," and (token.kind ~= "name" or value == "in" or (symbol(index - 1) ~= "local" and symbol(index - 1) ~= "for" and symbol(index - 1) ~= ",")) then
			declares = false
		end
		table.insert(kept, token)
		index += 1
	end
	return kept
end

function Analysis.analyze(source: string, module: string?, where: string?, target: any)
	local tokens = withoutTypes(Tokenizer.tokenize(source))
	local script: any = {}
	local file: File = { module = module, where = where, target = target, source = source, siblings = {}, cleans = {}, reduces = false, watches = false, requires = {}, extends = {}, listeners = {}, readers = {}, whole = nil, hearsPlayers = false, limited = false }
	script.tokens, script.file = tokens, file

	-- Strings are never treated as code, so asking for a value only matches names and symbols.
	local codes: { [number]: string } = table.create(#tokens)
	local names: { [number]: boolean } = table.create(#tokens)
	local mentions: Set = {}
	for index, token in tokens do
		if token.kind ~= "string" then
			codes[index] = token.value
		end
		if token.kind == "name" then
			names[index] = true
			mentions[token.value] = true
		end
	end
	local function code(index: number): string?
		return codes[index]
	end
	local function isName(index: number): boolean
		return names[index] == true
	end
	script.code, script.isName, script.mentions = code, isName, mentions

	-- Match every block and bracket with its end, in one pass.
	local ends: { [number]: number } = {}
	local opens: { [number]: number } = {}
	local inTable: { [number]: boolean } = {}
	local ownerAt: { [number]: string } = {}
	do
		local stack: { { index: number, kind: string, values: number, owner: string? } } = { { index = 0, kind = "file", values = 0 } }
		local function close(index: number, isRight: (string) -> boolean)
			-- Ignore an end that matches nothing, so broken code can't derail the rest.
			for depth = #stack, 2, -1 do
				if isRight(stack[depth].kind) then
					ends[stack[depth].index] = index
					opens[index] = stack[depth].index
					for _ = depth, #stack do
						table.remove(stack)
					end
					return
				end
			end
		end
		local valueIf: { [number]: boolean } = {}
		for index = 1, #tokens do
			local value, frame = code(index), stack[#stack]
			inTable[index] = frame.kind == "{"
			if frame.kind == "{" and frame.owner then
				ownerAt[index] = frame.owner
			end
			local previous = code(index - 1)
			if value == "(" or value == "[" or value == "{" then
				local owner = if value == "{" and previous == "=" and isName(index - 2) then code(index - 2) else nil
				table.insert(stack, { index = index, kind = value :: string, values = 0, owner = owner })
			elseif value == ")" or value == "]" or value == "}" then
				close(index, function(kind)
					return CLOSERS[kind] == value
				end)
			elseif isName(index) and previous ~= "." and previous ~= ":" then
				if value == "function" or value == "do" or value == "repeat" then
					table.insert(stack, { index = index, kind = "block", values = 0 })
				elseif value == "if" then
					-- "x = if a then b else c" is a value and has no "end".
					if BEFORE_VALUE[previous or ""] or valueIf[index] or (previous == "then" and frame.values > 0) then
						frame.values += 1
					else
						table.insert(stack, { index = index, kind = "block", values = 0 })
					end
				elseif value == "else" and frame.values > 0 then
					frame.values -= 1
					valueIf[index + 1] = true
				elseif value == "end" or value == "until" then
					close(index, function(kind)
						return kind == "block"
					end)
				end
			end
		end
	end
	local function endOf(index: number): number
		return ends[index] or #tokens
	end
	script.endOf, script.opens, script.inTable = endOf, opens, inTable

	-- Functions -------------------------------------------------------------------------

	local functions: { Func } = {}
	local functionAt: { [number]: Func } = {}
	local functionNamed: { [string]: Func } = {}
	local siblings = file.siblings
	local function newRecord(line: number): Record
		return { name = nil, module = module, owner = nil, params = {}, line = line, method = false, rest = nil, own = {}, calls = {}, ends = {}, passes = {}, stores = {}, file = file }
	end
	for index = 1, #tokens do
		if code(index) == "function" and code(index - 1) ~= "." then
			local func: Func = {
				name = nil, owner = nil, method = false, params = {}, types = {}, start = index, first = index + 1, last = endOf(index), line = tokens[index].line, literal = true,
				record = newRecord(tokens[index].line),
			}
			local cursor = index + 1
			while isName(cursor) or code(cursor) == "." or code(cursor) == ":" do
				if isName(cursor) then
					func.owner = func.name
					func.name = code(cursor)
					func.literal = false
				elseif code(cursor) == ":" then
					func.method = true
				end
				cursor += 1
			end
			if not func.name and code(index - 1) == "=" and isName(index - 2) then
				func.name = code(index - 2)
				func.owner = if code(index - 3) == "." then code(index - 4) else ownerAt[index]
			elseif not func.name and code(index - 1) == "=" and code(index - 2) == "]" then
				-- actions["rename"] = function() ... end
				local open = opens[index - 2] or index
				func.owner = if isName(open - 1) and code(open) == "[" then code(open - 1) else ownerAt[index]
				func.name = if tokens[open + 1] and tokens[open + 1].kind == "string" then tokens[open + 1].value else nil
			end
			if code(cursor) == "<" then
				while cursor < #tokens and code(cursor) ~= "(" do
					cursor += 1
				end
			end
			if code(cursor) == "(" then
				local close = endOf(cursor)
				cursor += 1
				local depth, expectName = 0, true
				while cursor < close do
					local value = code(cursor)
					if depth == 0 and value == "," then
						expectName = true
					elseif expectName and (isName(cursor) or value == "...") then
						table.insert(func.params, value :: string)
						table.insert(func.types, if code(cursor + 1) == ":" then code(cursor + 2) or "" else "")
						expectName = false
					elseif value == "(" or value == "{" or value == "<" then
						depth += 1
					elseif value == ")" or value == "}" or value == ">" then
						depth -= 1
					end
					cursor += 1
				end
				func.first = close + 1
			end
			func.record.name, func.record.method, func.record.rest = func.name, func.method, table.find(func.params, "...")
			func.record.owner, func.record.params = func.owner, func.params
			table.insert(functions, func)
			functionAt[index] = func
			if func.name then
				functionNamed[func.name] = func
				siblings[func.name] = func.record
			end
		end
	end
	script.functions, script.functionAt, script.functionNamed = functions, functionAt, functionNamed
	-- Code outside every function, treated as one more function without parameters.
	script.main = { params = {}, types = {}, first = 1, last = #tokens, start = 0, line = 1, method = false, literal = true, record = newRecord(1) }
	local inFunction: { [number]: boolean } = {}
	do
		local covered = 0
		for _, func in functions do
			if func.start > covered then
				covered = func.last
				for index = func.start, func.last do
					inFunction[index] = true
				end
			end
		end
	end
	script.inFunction = inFunction
	-- Which function each "return" belongs to.
	local returnsFrom: { [number]: Func } = {}
	do
		local open, position = {}, 1
		for index = 1, if #functions > 0 then #tokens else 0 do
			while #open > 0 and open[#open].last < index do
				table.remove(open)
			end
			if functions[position] and functions[position].start == index then
				table.insert(open, functions[position])
				position += 1
			elseif code(index) == "return" then
				returnsFrom[index] = open[#open]
			end
		end
	end

	-- Last token of the value that starts at `index`.
	local function valueEnd(index: number, limit: number): number
		local cursor, ifs = index, 0
		while cursor <= limit do
			local value = code(cursor)
			if value == "if" then
				ifs += 1 -- local rank = if points > 100 then "Gold" else "Silver"
			elseif value == "else" then
				ifs -= 1
			end
			if functionAt[cursor] or value == "(" or value == "{" or value == "[" then
				cursor = math.min(endOf(cursor), limit)
				value = code(cursor)
			elseif value == ")" or value == "}" or value == "]" or value == ";" or value == "," or value == "end" or value == "until" then
				return cursor - 1
			end
			local token, nextToken = tokens[cursor], tokens[cursor + 1]
			if not nextToken or cursor >= limit then
				return cursor
			end
			local isOperand = token.kind == "string" or token.kind == "number" or value == ")" or value == "]" or value == "}" or value == "end" or (token.kind == "name" and not NOT_OPERANDS[value :: string])
			-- A value directly followed by a name is over: the name starts the next statement.
			if isOperand and nextToken.kind == "name" and not nextToken.joined and (not CONTINUES[nextToken.value] or ifs <= 0 and (nextToken.value == "else" or nextToken.value == "elseif")) then
				return cursor
			end
			cursor += 1
		end
		return limit
	end
	-- Splits "a, b(c, d)" into the ranges of its separate values.
	local function values(first: number, limit: number): { { first: number, last: number } }
		local list = {}
		while first <= limit do
			local last = valueEnd(first, limit)
			if last < first then
				break
			end
			table.insert(list, { first = first, last = last })
			if code(last + 1) ~= "," then
				break
			end
			first = last + 2
		end
		return list
	end
	script.values = values

	-- Names --------------------------------------------------------------------------------

	-- What the value ending at `index` is called: "a.b.C", a:WaitForChild("C") and a["C"] are all "C".
	local paths: { [string]: string } = {}
	local function nameEnding(index: number): string?
		if isName(index) then
			return paths[code(index) :: string] or code(index)
		end
		local open = opens[index]
		local inner = if open then tokens[open + 1] else nil
		if not open or not inner or inner.kind ~= "string" then
			return nil
		end
		local isChild = code(index) == "]" and open + 2 == index
		if code(index) == ")" and (open + 2 == index or code(open + 2) == ",") and isName(open - 1) then
			local caller = code(open - 1) :: string
			local lower = string.lower(caller)
			isChild = GETS_CHILD[caller] == true
			for _, pattern in if isChild or caller == "GetAttribute" then {} else NAMES_CHILD do
				isChild = isChild or string.find(lower, pattern) ~= nil
			end
		end
		return if isChild then string.match(inner.value, "([^/]+)$") or inner.value else nil
	end
	script.nameEnding = nameEnding

	-- Which module each "local X = require(...)" name stands for, and which one made each object.
	local aliases: { [string]: string } = {}
	local madeBy: { [string]: string } = {}
	local loopNames: { [string]: number } = {}
	-- "for name, handler in handlers do": both names stand for everything in that table.
	local loopTable: { [string]: string } = {}
	local topLocals: { [string]: boolean } = {}
	local fills: { [string]: boolean } = {}
	local assigned: { [string]: { first: number, last: number } } = {}
	-- "local move = Moves[name]" and "routes = { Buy = Shop.buy }": which table a function comes out of.
	local pickedFrom: { [string]: string } = {}
	local refs: { [string]: { number } } = {}
	local function addRef(holder: string?, at: number)
		-- Only "Module.function" that isn't called on the spot.
		if holder and isName(at) and code(at + 1) == "." and isName(at + 2) and (code(at + 3) == "," or code(at + 3) == "}" or code(at + 3) == ";" or tokens[at + 3] == nil or tokens[at + 3].line > tokens[at].line) then
			refs[holder] = refs[holder] or {}
			table.insert(refs[holder], at + 2)
		end
	end
	script.loads = {}
	script.loadsInLoop = false
	for index = 1, #tokens do
		local value = code(index)
		if value == "for" and isName(index) then
			local cursor = index + 1
			while isName(cursor) and code(cursor) ~= "in" and cursor < index + 8 do
				loopNames[code(cursor) :: string] = index
				cursor += if code(cursor + 1) == "," then 2 else 1
			end
			local list = if (code(cursor + 1) == "pairs" or code(cursor + 1) == "ipairs") and code(cursor + 2) == "(" then cursor + 3 else cursor + 1
			if code(cursor) == "in" and isName(list) and (code(list + 1) == "do" or code(list + 1) == ")") then
				for at = index + 1, cursor - 1 do
					if isName(at) then
						loopTable[code(at) :: string] = code(list) :: string
						pickedFrom[code(at) :: string] = code(list) :: string
					end
				end
			end
		elseif value == "local" and not inFunction[index] and code(index + 1) ~= "function" then
			local cursor = index + 1
			while isName(cursor) do
				topLocals[code(cursor) :: string] = true
				cursor += if code(cursor + 1) == "," then 2 else #tokens
			end
		elseif value == "insert" and code(index + 1) == "(" and code(index - 2) == "table" and isName(index + 2) then
			local last = index + 2
			while code(last + 1) == "." do
				last += 2
			end
			fills[code(last) or ""] = true
		elseif value == "=" and code(index - 1) == "]" then
			fills[code((opens[index - 1] or index) - 1) or ""] = true
			addRef(code((opens[index - 1] or index) - 1), index + 1)
		elseif value == "=" and inTable[index] and ownerAt[index] then
			addRef(ownerAt[index], index + 1)
		elseif value == "=" and isName(index - 1) and not inTable[index] then
			local range = values(index + 1, #tokens)[1]
			if range and not functionAt[range.first] then
				local name = code(index - 1) :: string
				assigned[name] = range
				if range.last - range.first < 12 and code(index - 2) ~= "." and (code(range.last) == ")" or code(range.last) == "]" or code(range.last - 1) == ".") then
					paths[name] = nameEnding(range.last)
				end
				local open = if code(range.last) == "]" then opens[range.last] else nil
				if open and isName(open - 1) and tokens[open + 1] and tokens[open + 1].kind ~= "string" and tokens[open + 1].kind ~= "number" and code(index - 2) ~= "." then
					pickedFrom[name] = code(open - 1) :: string
				elseif code(index - 2) == "." then
					addRef(code(index - 3), index + 1)
					local made = assigned[code(index - 3) or ""]
					if name == "Name" and tokens[range.first].kind == "string" and range.first == range.last and made and code(made.first) == "Instance" then
						paths[code(index - 3) :: string] = tokens[range.first].value
					end
				end
			end
		elseif value == "require" and code(index + 1) == "(" and code(index - 1) ~= "." then
			local last = endOf(index + 1) - 1
			if last == index + 2 and loopNames[code(last) or ""] then
				script.loadsInLoop = true
			else
				local name = if tokens[last].kind == "string" then string.match(tokens[last].value, "([^/]+)$") else nameEnding(last)
				if name then
					file.requires[name] = true
					if not inFunction[index] then
						script.loads[name] = tokens[index].line
					end
					if code(index - 1) == "=" and isName(index - 2) then
						aliases[code(index - 2) :: string] = name
					end
				end
			end
		elseif (value == "GetService" or value == "GetController") and code(index - 2) ~= "game" and code(index + 1) == "(" and tokens[index + 2] and tokens[index + 2].kind == "string" then
			-- Knit.GetService("PetService")
			local start = index
			while code(start - 1) == "." or code(start - 1) == ":" do
				start -= 2
			end
			if code(start - 1) == "=" and isName(start - 2) then
				aliases[code(start - 2) :: string] = tokens[index + 2].value
				file.requires[tokens[index + 2].value] = true
			end
		elseif value == "OnServerEvent" or value == "OnServerInvoke" then
			file.hearsPlayers = true
		end
	end
	for name, range in assigned do
		-- local pet = Pet.new(...)
		if aliases[code(range.first) or ""] and (code(range.first + 1) == "." or code(range.first + 1) == ":") and code(range.first + 3) == "(" then
			madeBy[name] = aliases[code(range.first) :: string]
		end
	end
	script.aliases, script.paths, script.loopNames, script.assigned, script.pickedFrom = aliases, paths, loopNames, assigned, pickedFrom
	script.loopTable, script.refs = loopTable, refs
	-- Which classes this one is built on: "Spell.extend(...)" or "{ __index = Spell }".
	for index = 1, #tokens do
		local base = aliases[code(index) or ""]
		if base and code(index - 1) ~= "." and code(index - 1) ~= ":" then
			local method = if code(index + 1) == "." or code(index + 1) == ":" then string.lower(code(index + 2) or "") else nil
			if method and code(index + 3) == "(" and (string.find(method, "^extend") or string.find(method, "^inherit") or string.find(method, "^subclass")) then
				file.extends[base] = true
			elseif not method and code(index - 1) == "=" and code(index - 2) == "__index" then
				file.extends[base] = true
			elseif not method and code(index - 1) == "," and code(index + 1) == ")" then
				local open = opens[index + 1]
				if open and code(open - 1) == "setmetatable" and not inFunction[index] then
					file.extends[base] = true
				end
			end
		end
	end

	-- "string.sub(text)" and "text:sub()" give the same text back, but "Shop.remove(text)" may do anything.
	local LIBRARIES = { string = true, table = true, utf8 = true, math = true }
	local function keepsText(index: number): boolean
		local name = code(index) or ""
		local before = code(index - 1)
		if not KEEPS_TEXT[name] or functionNamed[name] then
			return false
		elseif before == "." then
			return LIBRARIES[code(index - 2) or ""] == true
		end
		return not ((name == "remove" or name == "clone" or name == "match") and before ~= ":") and not (before == ":" and (name == "remove" or name == "clone"))
	end

	local callCache: { [number]: Call } = {}
	-- A call to one function out of a table: "Moves[name](...)" or "local move = Moves[name] move.run(...)".
	local function anyOf(holder: string?, name: string, line: number): Call?
		if not holder or not (aliases[holder] or refs[holder]) then
			return nil
		end
		local options = {}
		for _, at in if name == "*" then refs[holder] or {} else {} do
			local root = code(at - 2) :: string
			table.insert(options, { name = code(at) :: string, module = if root == "self" then file.module else aliases[root] or root, receiver = root, colon = false, guess = nil, money = false, key = nil, shift = 0, line = line })
		end
		return { name = name, module = aliases[holder], receiver = holder, colon = false, guess = nil, money = false, key = nil, shift = 0, line = line, any = true, options = options }
	end
	local function callAt(index: number): Call
		if callCache[index] then
			return callCache[index]
		end
		if code(index) == "]" or pickedFrom[code(index) :: string] and code(index - 1) ~= "." and code(index - 1) ~= ":" then
			local open = if code(index) == "]" then opens[index] else nil
			local call = anyOf(if open then code(open - 1) else pickedFrom[code(index) :: string], "*", tokens[index].line)
			if call or open then
				callCache[index] = call or { name = "[]", module = nil, receiver = "?", colon = false, guess = nil, money = false, key = nil, shift = 0, line = tokens[index].line }
				return callCache[index]
			end
		elseif pickedFrom[code(index - 2) or ""] and (code(index - 1) == "." or code(index - 1) == ":") and code(index - 3) ~= "." then
			local call = anyOf(pickedFrom[code(index - 2) :: string], code(index) :: string, tokens[index].line)
			if call and call.module then
				call.colon = code(index - 1) == ":"
				callCache[index] = call
				return call
			end
		end
		local separator = code(index - 1)
		local receiver: string? = nil
		if separator == "." or separator == ":" then
			local at = index - 2
			if code(at) == "]" and opens[at] then
				at = opens[at] - 1 -- pets[id]:SetName(...)
			end
			receiver = if isName(at) then code(at) else "?"
			if receiver == "Server" and code(at - 1) == "." and code(at - 2) == "self" then
				receiver = "self" -- Knit: self.Server is the service itself.
			end
		end
		local module = if receiver == "self" then file.module elseif receiver then aliases[receiver] or madeBy[receiver] or receiver else aliases[code(index) :: string]
		local call: Call = { name = code(index) :: string, module = module, receiver = receiver, colon = separator == ":", guess = nil, money = false, key = nil, shift = 0, line = tokens[index].line }
		call.money = Analysis.isMoney(call.name) or (call.module ~= nil and Analysis.isMoney(call.module))
		if code(index + 1) == "(" then
			for inner = index + 2, math.min(endOf(index + 1), index + 12) do
				call.money = call.money or (tokens[inner].kind == "string" and Analysis.isMoney(tokens[inner].value))
			end
			local first = tokens[index + 2]
			if receiver and call.colon and (call.name == "Fire" or call.name == "FireDeferred") then
				call.key = "@" .. (nameEnding(index - 2) or receiver)
			elseif receiver and first and first.kind == "string" then
				call.key, call.shift = "@" .. (aliases[receiver] or receiver) .. ":" .. first.value, 1
			end
			-- Data.Set(player, "motto", text) and Data.Patch(player, { "pets", id, "name" }, text)
			if endOf(index + 1) - index < 60 then
				for position, range in values(index + 2, endOf(index + 1) - 1) do
					local last = if code(range.last) == "}" and code(range.first) == "{" then range.last - 1 else range.last
					if tokens[last].kind == "string" and not tokens[last].joined and (last < range.last or range.first == range.last) then
						call.strings = call.strings or {};
						(call.strings :: any)[position] = tokens[last].value
					end
				end
			end
		end
		if call.money then
			local lower = string.lower(call.name)
			for _, pattern in GIVES do
				call.guess = if string.find(lower, pattern) then "limit" else call.guess
			end
			for _, pattern in TAKES do
				call.guess = if string.find(lower, pattern) then "sign" else call.guess
			end
		end
		callCache[index] = call
		return call
	end
	script.callAt = callAt

	-- The function given at `index`: written right there, named, or belonging to another script.
	local function listenerAt(index: number): any?
		if functionAt[index] then
			return { record = functionAt[index].record, call = nil, file = file }
		end
		local last = index
		while code(last + 1) == "." or code(last + 1) == ":" do
			last += 2
		end
		if not isName(last) or code(last + 1) == "(" then
			return nil
		elseif last == index then
			local named = functionNamed[code(last) :: string]
			return if named then { record = named.record, call = nil, file = file } else nil
		end
		local call = table.clone(callAt(last))
		call.colon = false
		local own = functionNamed[call.name]
		if own and own.owner == code(index) and last == index + 2 then
			return { record = own.record, call = nil, file = file }
		end
		return { record = nil, call = call, file = file }
	end
	local function listen(key: string, listener: any?)
		if listener then
			file.listeners[key] = file.listeners[key] or {}
			table.insert(file.listeners[key], listener)
		end
	end
	for index = 1, #tokens do
		if isName(index) and code(index + 1) == "(" and (code(index - 1) == ":" or code(index - 1) == ".") then
			if CONNECTS[code(index) :: string] then
				local at = index - 2
				if code(at) == "Event" and code(at - 1) == "." then
					at -= 2
				end
				local name = nameEnding(at)
				if code(at) == "Changed" and code(at - 1) == "." and nameEnding(at - 2) then
					name = nameEnding(at - 2) :: string .. ".Changed"
				end
				if name then
					listen("@" .. name, listenerAt(index + 2))
				end
			elseif tokens[index + 2] and tokens[index + 2].kind == "string" and code(index + 3) == "," and callAt(index).key then
				-- EventBus:Subscribe("PetRenamed", function(...) end)
				local listener = listenerAt(index + 4)
				local root = code(index + 4) or ""
				if listener and (listener.record or root == "self" or aliases[root] or functionNamed[(listener.call :: Call).name]) then
					listen(callAt(index).key :: string, listener)
				end
			end
		end
	end

	-- What the script gives back when it is required, if that is a single function.
	for index = #tokens, 1, -1 do
		if code(index) == "return" and not inFunction[index] then
			local func = functionAt[index + 1] or (if index + 1 == #tokens then functionNamed[code(index + 1) or ""] else nil)
			file.whole = if func then func.record else nil
			script.returnAt = index
			break
		end
	end

	-- Facts about each function -----------------------------------------------------------------

	-- A function handed to task.spawn or an event runs on its own, but pcall waits for it.
	local function runsInPlace(func: Func): boolean
		local caller = code(func.start - 2)
		return code(func.start - 1) == "(" and (caller == "pcall" or caller == "xpcall")
	end
	script.runsInPlace = runsInPlace

	local function isPause(index: number): boolean
		local name = code(index)
		return isName(index) and (PAUSES[name :: string] == true or string.find(name :: string, "Async$") ~= nil) and code(index + 1) == "("
	end
	script.isPause = isPause

	-- Does a condition such as "if coins < price then" look like a payment or ownership check?
	-- `weak` is told about calls that only sound like one, such as "canBuy(player)".
	local function conditionIsPayment(func: Func, first: number, last: number, weak: (number) -> ()): boolean
		-- "data.Hats:FindFirstChild(hat.Name)", where data belongs to the player, is a list of what they own.
		local function isOwnList(index: number): boolean
			if code(index) ~= "FindFirstChild" or code(index - 1) ~= ":" then
				return false
			end
			local root = index - 2
			while true do
				local name = code(root)
				if name == "Backpack" or name == "Character" or name == "StarterGear" or name == "PlayerGui" then
					return false
				elseif code(root - 1) ~= "." then
					break
				end
				root -= 2
			end
			local player, name = func.params[1], code(root)
			if name == player then
				return root < index - 2
			end
			local range = assigned[name or ""]
			local isTheirs = false
			for at = if range then range.first else 1, if range and range.last - range.first < 12 then range.last else 0 do
				if tokens[at].value == "Character" or tokens[at].value == "Backpack" then
					return false -- That is what they hold, not what they own.
				end
				isTheirs = isTheirs or (code(at) == player and code(at - 1) ~= ".")
			end
			return isTheirs
		end
		local compares, excused = false, false
		local function look(from: number, to: number, deep: boolean): boolean
			for index = from, to do
				local value = code(index)
				if value == "<" or value == ">" or value == "<=" or value == ">=" then
					compares = true
				elseif value == "#" then
					excused = true
				elseif isName(index) then
					local name = value :: string
					if CLOCKS[name] or hasWord(name, LIMIT_WORDS) then
						excused = true
					elseif hasWord(name, PAID_WORDS) or string.find(name, "^[cC]an%u") or string.find(name, "^[hH]as%u") then
						local sounds = hasWord(name, WEAK_WORDS) or string.find(name, "^[cC]an%u") or string.find(name, "^[hH]as%u")
						if sounds and code(index + 1) == "(" and not hasWord(name, STRONG_PAID) then
							weak(index)
						else
							return true
						end
					elseif isOwnList(index) then
						return true
					end
					local range = if deep and code(index - 1) ~= "." then assigned[name] else nil
					if range and range.last - range.first < 20 and look(range.first, range.last, false) then
						return true
					end
				end
			end
			return false
		end
		return look(first, last, true) or (compares and not excused)
	end

	-- The bracket that surrounds a token.
	local function outerOpen(index: number): number
		local at = index - 1
		while at > 0 and not CLOSERS[code(at) or ""] do
			at = if opens[at] and CLOSERS[code(opens[at]) or ""] then opens[at] - 1 else at - 1
		end
		return at
	end
	script.outerOpen = outerOpen

	-- Every name used by code that runs when a player's message arrives.
	local remoteUses: Set? = nil
	if file.hearsPlayers then
		local queue: { Func }, visited: { [Func]: boolean } = {}, {}
		for index = 1, #tokens do
			if code(index) == "OnServerEvent" or code(index) == "OnServerInvoke" then
				for at = index + 1, math.min(index + 8, #tokens) do
					local func = functionAt[at] or (if isName(at) then functionNamed[code(at) :: string] else nil)
					if func then
						table.insert(queue, func)
						break
					end
				end
			end
		end
		local uses: Set = {}
		while #queue > 0 do
			local func = table.remove(queue) :: Func
			if not visited[func] then
				visited[func] = true
				for index = func.first, func.last do
					if isName(index) then
						uses[code(index) :: string] = true
						if functionNamed[code(index) :: string] then
							table.insert(queue, functionNamed[code(index) :: string])
						end
					end
				end
			end
		end
		remoteUses = uses
	end

	-- "if player.UserId == 123" and "table.find(MODS, player.UserId)" check who someone is. Comparing two
	-- ids the function was given, or just writing an id down, doesn't.
	local function checksWho(func: Func, index: number): boolean
		local first = index
		while code(first - 1) == "." do
			first -= 2
		end
		local before, after = code(first - 1), code(index + 1)
		if before == "==" or before == "~=" or after == "==" or after == "~=" then
			local other = if after == "==" or after == "~=" then index + 2 else first - 2
			return not table.find(func.params, code(other) or "")
		end
		local open = outerOpen(index)
		return code(open) == "[" or (code(open) == "(" and code(open - 1) ~= "insert" and code(open - 1) ~= "tostring")
	end

	-- First token of "a.b.c" that ends at `index`.
	local function chainStart(index: number): number
		while (code(index - 1) == "." or code(index - 1) == ":") and isName(index - 2) do
			index -= 2
		end
		return index
	end
	local startsBody: { [number]: boolean } = {}
	for _, func in functions do
		startsBody[func.first] = true
	end
	local function startsStatement(index: number): boolean
		local before = tokens[index - 1]
		if not before or STARTS_STATEMENT[before.value] or startsBody[index] then
			return true
		end
		return before.line < tokens[index].line and not NEEDS_MORE[before.value]
	end
	script.chainStart, script.startsStatement = chainStart, startsStatement
	-- "RunService.Heartbeat:Connect(...)" where nobody keeps the connection, so it can never be stopped.
	local function startsLoop(func: Func, index: number): boolean
		if code(index - 1) ~= "." or code(index + 1) ~= ":" or code(index + 2) ~= "Connect" or not startsStatement(chainStart(index)) then
			return false
		end
		for at = func.first, index do
			if code(at) == "=" and code(at + 1) == "true" then
				return false -- if started then return end started = true
			end
		end
		return true
	end

	local function addWeak(record: Record, fact: string, index: number)
		local weak = record.weak or {}
		record.weak = weak
		weak[fact] = weak[fact] or {}
		table.insert(weak[fact], callAt(index))
	end

	for _, func in functions do
		local record = func.record
		local pausesFrom = func.first
		for index = func.first, func.last do
			if isName(index) then
				local name = code(index) :: string
				if name == "FilterStringAsync" or string.find(name, "^GetNonChatStringFor") or string.find(name, "^GetChatForUser") then
					record.own.filters = true
				end
				if hasWord(name, LIMIT_WORDS) or (CLOCKS[name] and code(index + 1) == "(") or name == "DateTime" then
					record.own.limits = true
					file.limited = true
				end
				if name == "pcall" or name == "xpcall" then
					record.own.guards = true
				elseif name == "GetAsync" and code(index - 1) == ":" and not string.find(string.lower(code(index - 2) or ""), "http") then
					record.own.loads = true
				elseif name == "return" and code(index + 1) == "tonumber" then
					record.own.number = true
				elseif FRAME_EVENTS[name] and not record.stackLine and startsLoop(func, index) then
					record.stackLine = tokens[index].line
				end
				local isWeak = hasWord(name, WEAK_WORDS) or string.find(name, "^[cC]an%u") ~= nil
				if hasWord(name, CLOSE_WORDS) or string.find(name, "^[cC]an%u") then
					if isWeak and code(index + 1) == "(" and code(index - 1) ~= "function" then
						addWeak(record, "close", index)
					else
						record.own.close = true
					end
				end
				if hasWord(name, ADMIN_WORDS) or string.find(name, "^is%u") and hasWord(name, { "mod", "dev", "staff" }) or (name == "UserId" and checksWho(func, index)) then
					record.own.admin = true
				end
				if hasWord(name, PAYS) then
					record.own.paid = true
				end
				if (name == "type" or name == "typeof" or hasWord(name, INSPECTS)) and code(index + 1) == "(" then
					-- It looks at what was sent, not only at the player or the name of the route.
					for inner = index + 2, endOf(index + 1) - 1 do
						local position = table.find(func.params, code(inner) or "")
						if position and position > 1 and (position > 2 or #func.params == 2) and code(inner - 1) ~= "." and (position > 2 or code(inner + 1) == "[") then
							record.own.inspects = true
						end
					end
				end
				if not record.own.paid and (name == "if" or name == "elseif" or name == "return") then
					local last = index
					while last < math.min(func.last, #tokens - 1) and code(last + 1) ~= "then" and last < index + 40 and (name ~= "return" or tokens[last + 1].line == tokens[index].line) do
						last += 1
					end
					record.own.paid = conditionIsPayment(func, index + 1, last, function(at)
						addWeak(record, "paid", at)
					end) or nil :: any
				end
				local inner = functionAt[index]
				if inner and not runsInPlace(inner) then
					pausesFrom = math.max(pausesFrom, inner.last + 1)
				end
				if index >= pausesFrom and isPause(index) then
					record.own.pauses = true
					-- Saving takes a moment, but only when there is something to save.
					record.own.waits = record.own.waits or not STORE_CALLS[name] or nil
				end
				if hasWord(name, OWNER_WORDS) and string.find(string.lower(name), "own") then
					record.own.owner = true
				end
				if name ~= func.name and code(index - 1) ~= "function" and (code(index + 1) == "(" or functionNamed[name]) then
					table.insert(record.calls, callAt(index))
				end
			end
		end
		if remoteUses then
			-- "routes[action] = callback": whatever is given here will be run for players.
			local cameFrom: { [string]: number } = {}
			for position, name in func.params do
				cameFrom[name] = position
			end
			local isConnected = false
			for index = func.first, func.last do
				-- remote.OnServerEvent:Connect(callback), or one that calls callback(player, ...)
				isConnected = isConnected or code(index) == "OnServerEvent" or code(index) == "OnServerInvoke"
				local given = if isConnected and isName(index) and code(index - 1) ~= "." and code(index - 1) ~= ":" then cameFrom[code(index) :: string] else nil
				if given and (code(index + 1) == "(" and #values(index + 2, endOf(index + 1) - 1) > 0 or (code(index - 1) == "(" and code(index + 1) == ")" and CONNECTS[code(index - 2) or ""])) then
					record.registers = record.registers or {};
					(record.registers :: any)[given] = true
				end
				if code(index) == "in" and isName(index - 1) then
					local last = index + 1
					while last < func.last and code(last + 1) ~= "do" do
						last += 1
					end
					local origin = if code(last) == ")" then last - 1 else last
					cameFrom[code(index - 1) :: string] = cameFrom[code(origin) or ""]
				elseif code(index) == "=" and (code(index - 1) == "]" or inTable[index]) and isName(index + 1) then
					local bracket = if code(index - 1) == "]" then index - 1 else outerOpen(index) - 2
					local holder = if code(bracket) == "]" and opens[bracket] then code(opens[bracket] - 1) else nil
					local position = cameFrom[code(index + 1) :: string]
					local after = code(index + 2)
					if position and remoteUses[holder or ""] and after ~= "." and after ~= ":" and after ~= "(" and after ~= "[" then
						record.registers = record.registers or {};
						(record.registers :: any)[position] = true
					end
				end
			end
		end
	end

	-- Functions whose errors are caught, because something runs them inside pcall.
	local guarded: { [Func]: boolean } = {}
	local guardedNames: { [string]: boolean } = {}
	local function guard(func: Func)
		if guarded[func] then
			return
		end
		guarded[func] = true
		for _, call in func.record.calls do
			guardedNames[call.name] = true
			if functionNamed[call.name] then
				guard(functionNamed[call.name])
			end
		end
	end
	function script.findGuards(context: Context?)
		for index = 1, #tokens do
			local name = code(index)
			if isName(index) and code(index + 1) == "(" and code(index - 1) ~= "function" then
				local isPcall = name == "pcall" or name == "xpcall"
				local isPromise = code(index - 2) == "Promise" and (name == "try" or name == "new")
				local ranges = nil
				for inner = index + 2, if isPcall or isPromise then index + 2 else math.min(endOf(index + 1), index + 10) do
					if functionAt[inner] or isPcall then
						ranges = values(index + 2, endOf(index + 1) - 1)
						break
					end
				end
				if ranges and not isPcall and not isPromise then
					-- A helper such as retry(3, function() ... end), here or in another script.
					local records, exact = Follow.candidates(callAt(index), file, context)
					if not (exact and records[1] and records[1].own.guards) then
						ranges = nil
					end
				end
				for _, range in ranges or {} do
					local func = functionAt[range.first]
					if func then
						guard(func)
					elseif isPcall and isName(range.last) then
						local given = code(range.last) :: string
						guardedNames[given] = true
						if functionNamed[given] then
							guard(functionNamed[given])
						end
					end
				end
			end
		end
	end
	script.guarded, script.guardedNames = guarded, guardedNames
	-- Calls `visit` with every function given to another function, such as retry(3, load) or Limits.use(check).
	-- `func` is that function, unless it is in another script.
	function script.eachGiven(visit: (index: number, range: any, count: number, func: Func?) -> ())
		for index = 1, #tokens do
			if isName(index) and code(index + 1) == "(" and code(index - 1) ~= "function" and code(index + 2) ~= ")" then
				local close = endOf(index + 1)
				local ranges = values(index + 2, close - 1)
				for _, range in ranges do
					local func = functionAt[range.first]
					local isPath = isName(range.last) and range.last == range.first + 2 and code(range.last - 1) == "."
					if not func and isName(range.last) and (isPath or range.first == range.last) then
						func = functionNamed[code(range.last) :: string]
						if func and isPath and func.owner ~= code(range.first) then
							func = nil
						end
					end
					if func or (isPath and aliases[code(range.first) :: string]) then
						visit(index, range, #ranges, func)
					end
				end
			end
		end
	end

	-- Short names for a player's stats: "local c = player.leaderstats.Coins".
	local moneyNames: { [string]: boolean } = {}
	for index = 1, #tokens do
		if code(index) == "=" and isName(index - 1) and code(index - 2) ~= "." and not inTable[index] then
			local range = values(index + 1, #tokens)[1]
			if range and range.last - range.first < 14 and not functionAt[range.first] then
				for inner = range.first, range.last do
					if tokens[inner].kind ~= "symbol" and Analysis.isMoney(tokens[inner].value) then
						moneyNames[code(index - 1) :: string] = true
					end
				end
			end
		end
	end
	-- Reads back along "player.leaderstats.Coins" to see whether it is about money or stats.
	local function pathIsMoney(at: number): boolean
		local line = tokens[at] and tokens[at].line
		while tokens[at] and tokens[at].line == line and not STATEMENT_EDGES[code(at) or ""] do
			if tokens[at].kind ~= "symbol" and (Analysis.isMoney(tokens[at].value) or (isName(at) and moneyNames[code(at) :: string])) then
				return true
			end
			at -= 1
		end
		return false
	end
	script.pathIsMoney = pathIsMoney

	-- Player input ------------------------------------------------------------------------

	-- `params` are the parameters a value came from, and `stored` the places it was kept in before.
	-- `through` are the calls it went through, because one of them may turn out to be a filter, and `after` the
	-- ones since it was last read from where it was stored.
	type Params = { [number]: boolean }
	-- `parts` are the fields of a new table that hold what the player sent, or nil if it may be any of them.
	-- `text` and `amount` are about the whole value, `given` and `counts` only about the parts that came from the
	-- parameters.
	type Known = { text: string?, given: string?, counts: boolean?, amount: boolean, params: Params, stored: Set, through: { Call }, after: { Call }, names: Set, field: boolean, fields: Set?, parts: Set?, cleaned: { [string]: any }?, sent: boolean?, done: Set?, leak: Step? }

	-- What the code checks about each name. Comparing with zero or one is a "sign" check, anything else a
	-- "limit". "object" means it must be a real object, and "owner" that the code checks whose it is.
	-- Also returns the types it insists on, as in: if type(data.words) ~= "string" then return end
	-- "machines[machine]" only checks something if the code stops, or does less, when nothing is there.
	-- Returns 0 when it does from here on, or the first and last token of the part that is only run then.
	local function gate(func: Func, index: number): (number?, number?)
		local at = index - 1
		while at > func.first and tokens[at].line >= tokens[index].line - 3 do
			local value = code(at)
			if value == "if" or value == "elseif" or value == "assert" or value == "while" or value == "and" or value == "or" or value == "not" or value == "return" then
				return 0
			elseif value == "=" and isName(at - 1) then
				local close = endOf(index)
				local name, line = code(at - 1), tokens[close].line
				if code(close + 1) == "." or code(close + 1) == ":" then
					return 0 -- It stops with an error when nothing is there.
				end
				for cursor = close + 1, func.last do
					if code(cursor) == name and code(cursor - 1) ~= "." and tokens[cursor].line >= line then
						if code(cursor - 1) == "if" and code(cursor + 1) == "then" then
							return cursor, endOf(cursor - 1)
						end
						return if code(cursor + 1) == "=" then nil else 0
					end
				end
				return nil
			elseif value == ";" or value == "then" or value == "do" or value == "=" or value == "end" then
				break
			end
			at -= 1
		end
		return if code(endOf(index) + 1) == ":" or code(endOf(index) + 1) == "." then 0 else nil
	end
	local function findChecks(func: Func, isOption: boolean?): ({ [string]: Set }, { [string]: string }, { [string]: number }, { [string]: { number } })
		local checks: { [string]: Set } = {}
		local types: { [string]: string } = {}
		local objectAt: { [string]: number } = {}
		local ownerIn: { [string]: { number } } = {}
		local function mark(name: string?, kind: string, index: number?)
			if name then
				checks[name] = checks[name] or {}
				checks[name][kind] = true
				checks[name].closed = checks[name].closed or kind == "limit" or nil
				if kind == "object" and index and not objectAt[name] then
					objectAt[name] = index
				end
			end
		end
		local function rootBefore(index: number): string?
			if not isName(index) then
				return nil
			end
			while code(index - 1) == "." and isName(index - 2) do
				index -= 2
			end
			return if code(index - 1) ~= "#" then code(index) else nil
		end
		-- "if not MAPS[name] then return end" means the name must be on the game's own list.
		-- "if BANNED[name] then return end" is the opposite, so it doesn't count.
		local function markListed(name: string?, first: number, last: number)
			while code(first - 1) == "." or code(first - 1) == ":" do
				first -= 2
			end
			local before = code(first - 1)
			if before == "not" or before == "=" then
				mark(name, "listed")
			elseif before == "if" or before == "elseif" or before == "and" or before == "or" or before == "(" then
				local cursor = last
				while cursor < func.last and code(cursor) ~= "then" and cursor < last + 40 do
					cursor += 1
				end
				if code(cursor + 1) ~= "return" and code(cursor + 1) ~= "continue" then
					mark(name, "listed")
				end
			end
		end
		-- "local park = Park.Of(player)": whatever comes out of park belongs to that player.
		local theirs: { [string]: boolean } = {}
		local function isTheirs(first: number, last: number): boolean
			for at = first, last do
				if isName(at) and code(at - 1) ~= "." and code(at - 1) ~= ":" and (code(at + 1) == ")" or code(at + 1) == "]") and Analysis.PLAYER_NAMES[string.lower(code(at) :: string)] and code(at) == func.params[1] then
					return true
				end
			end
			return false
		end
		for index = func.first, func.last do
			local value = code(index)
			if value == "=" and code(index - 2) == "local" and isName(index - 1) and isName(index + 1) then
				local last = valueEnd(index + 1, func.last)
				if last - index < 14 and (code(last) == ")" or code(last) == "]") and isTheirs(index + 1, last) then
					theirs[code(index - 1) :: string] = true
				elseif theirs[code(index + 1) :: string] and code(index + 2) == ":" and code(index + 4) == "(" and endOf(index + 4) == last then
					local name = code(index - 1)
					for at = last + 1, math.min(last + 8, func.last) do
						if code(at) == name and (code(at - 1) == "if" or code(at - 1) == "not") then
							mark(name, "owner")
						end
					end
				end
			end
			if value == "[" and isName(index - 1) and isName(index + 1) and endOf(index) == index + 2 and code(index + 3) ~= "=" then
				markListed(code(index + 1), index - 1, index + 2)
			elseif (value == "FindFirstChild" or (value == "find" and code(index - 2) == "table")) and code(index + 1) == "(" then
				local close = endOf(index + 1)
				local at = if value == "find" then close - 1 else index + 2
				if isName(at) and code(at - 1) ~= "." then
					markListed(code(at), index, close)
				end
			end
			if isName(index) and code(index + 1) == ":" and code(index + 3) == "(" then
				-- A fake item is a plain table, so calling a method on it stops the script.
				mark(value, "object", index)
				local argument, attribute = code(index + 4), tokens[index + 4]
				local isOther = code(index + 2) == "GetAttribute" and attribute ~= nil and attribute.kind == "string" and not hasWord(attribute.value, OWNER_WORDS)
				if OWNER_CALLS[code(index + 2) :: string] and not isOther and argument ~= "workspace" and argument ~= "Workspace" and not (argument == "game" and code(index + 6) == "Workspace") then
					mark(value, "owner")
				end
			elseif (value == "typeof" or value == "type") and code(index + 1) == "(" then
				local close = endOf(index + 1)
				local wanted = tokens[close + 2]
				if wanted and wanted.kind == "string" and (code(close + 1) == "==" or code(close + 1) == "~=") then
					local path = {}
					for inner = index + 2, close - 1 do
						table.insert(path, tokens[inner].value)
					end
					if wanted.value == "Instance" then
						mark(path[1], "object", index)
					else
						types[table.concat(path)] = wanted.value
					end
				end
			end
			if value == "==" or value == "~=" then
				-- world:Get(entity, Components.Owner).userId == player.UserId is about the owner of entity.
				local first, names = index - 1, {}
				local isAbout = isName(index + 1) and hasWord(code(index + 3) or code(index + 1) :: string, OWNER_WORDS)
				while first > func.first and first > index - 30 do
					local open = opens[first]
					if code(first) == ")" and open then
						for _, range in values(open + 1, first - 1) do
							if range.first == range.last and isName(range.first) then
								table.insert(names, code(range.first))
							end
							isAbout = isAbout or hasWord(tokens[range.last].value, OWNER_WORDS)
						end
						first = open - 1
					elseif isName(first) then
						isAbout = isAbout or hasWord(code(first) :: string, OWNER_WORDS)
						first -= 1
					elseif code(first) == "." or code(first) == ":" then
						first -= 1
					else
						break
					end
				end
				for _, name in if isAbout then names else {} do
					mark(name, "owner")
				end
			end
			if value == "<" or value == ">" or value == "<=" or value == ">=" or value == "==" then
				local left, right = tokens[index - 1], tokens[index + 1]
				if left and right then
					local function kindFor(other): { string }
						if value == "==" then
							for at = index + 2, math.min(index + 14, func.last) do
								-- "if amount == 0 then return end" stops one number, not all the bad ones.
								if code(at) == "then" then
									if other.kind == "number" and code(at + 1) == "return" then
										return {}
									end
									break
								end
							end
							local fixed = other.kind == "number" or (other.kind == "name" and other.value ~= "nil" and other.value ~= "true" and other.value ~= "false")
							return if fixed then { "sign", "limit" } else {}
						end
						return if other.kind == "number" and (tonumber(other.value) or 2) <= 1 then { "sign" } else { "limit" }
					end
					if value ~= "==" or (right.kind == "name" and right.value ~= "nil" and right.value ~= "true" and right.value ~= "false") then
						mark(rootBefore(index - 1), "owner")
					end
					for _, kind in kindFor(right) do
						mark(rootBefore(index - 1), kind)
					end
					for _, kind in kindFor(left) do
						mark(if isName(index + 1) then code(index + 1) else nil, kind)
					end
				end
			elseif value == "[" and isName(index - 1) and isName(index + 1) and endOf(index) == index + 2 then
				for _, kind in { "sign", "limit" } do
					mark(code(index + 1), kind)
				end
				local from, last = gate(func, index)
				if from == 0 then
					mark(code(index + 1), "owner")
				elseif from then
					ownerIn[code(index + 1) :: string] = { from, last :: number }
				end
			elseif isName(index) and code(index + 1) == "(" then
				local module = if code(index - 1) == "." or code(index - 1) == ":" then code(index - 2) or "" else ""
				if hasWord(value :: string, CHECK_WORDS) or hasWord(module, { "valid", "schema", "verif" }) or string.find(value :: string, "^can%u") then
					-- "local check = checks[action.type]": some of those functions may forget about the amount.
					local forgets, position = {}, 1
					for _, option in if pickedFrom[value :: string] and not isOption then script.functions else {} do
						if option.name and option.owner == pickedFrom[value :: string] and option ~= func then
							forgets[option.name] = option
						end
					end
					for inner = index + 2, endOf(index + 1) - 1 do
						if code(inner) == "," then
							position += 1
						elseif isName(inner) and code(inner - 1) ~= "." and next(forgets) then
							local open = {}
							for name, option in forgets do
								local param = findChecks(option, true)[option.params[position] or ""]
								if option.params[position] and not (param and param.limit) then
									open[name] = true
								end
							end
							checks[code(inner) :: string] = checks[code(inner) :: string] or {}
							checks[code(inner) :: string].open = if next(open) then open else nil
						end
						if isName(inner) then
							-- "stillOwns(player, offer.pets)" says nothing about offer.coins.
							local isPart = code(inner + 1) == "." and string.find(string.lower(value :: string), "own") ~= nil
							for _, kind in if isPart then { "owner" } else { "sign", "limit", "object", "owner" } do
								local name = code(inner) :: string
								local before = checks[name] and checks[name].closed
								mark(name, kind, index)
								checks[name].closed = before
							end
						end
					end
				end
			end
		end
		return checks, types, objectAt, ownerIn
	end

	-- Follows a function's parameters to where they are shown, added to a player's stats, stored, or passed on.
	-- `skip` is how many parameters to trust: the player that Roblox itself passes to a handler.
	-- `isEarly` means other scripts may not have been read yet, so leave questions about them for later.
	function script.trace(func: Func, skip: number, context: Context?, isEarly: boolean?)
		local from: { [string]: Known? } = {}
		local found = { shows = {}, amounts = {}, passes = {}, picks = {}, stores = {}, keeps = {}, deletes = {}, hits = {}, kicks = {}, items = {}, values = {} }
		-- Anything the player picked: what they sent, or what was looked up using it.
		local chosen: { [string]: Params? } = {}
		local declared: { [string]: boolean } = {}
		local madeHere: { [string]: boolean? } = {}
		local isMain = func == script.main
		for index, name in func.params do
			local kind = func.types[index]
			declared[name] = true
			if (index > skip or name == "...") and name ~= "self" then
				chosen[name] = { [index] = true }
				if kind ~= "boolean" and kind ~= "Instance" and kind ~= "Player" and not Analysis.PLAYER_NAMES[string.lower(name)] then
					local text = if kind == "number" then nil elseif kind == "string" or hasWord(name, TEXT_WORDS) then "text" else "unknown"
					from[name] = { text = text, given = text, amount = text ~= "text", counts = text ~= "text", params = { [index] = true }, stored = {}, through = {}, after = {}, names = { [name] = true }, field = false }
				end
			end
		end
		local checks, types, objectAt, ownerIn = findChecks(func)
		-- Names for things that were stored earlier: "local target = job.target" keeps "target".
		local kept: { [string]: string? } = {}
		local function isOwned(name: string, index: number): boolean
			local part = ownerIn[name]
			return (checks[name] ~= nil and checks[name].owner == true) or (part ~= nil and index > part[1] and index < part[2])
		end
		-- Where the thing that ends at `at` was stored, such as "badUserId" for GetPlayerByUserId(report.badUserId).
		local function keptAs(at: number): string?
			if code(at) == ")" and code(at - 1) == "(" and code(at - 2) == "Clone" then
				at -= 4 -- job.tool:Clone()
			end
			while code(at) == ")" and opens[at] and opens[at] < at - 1 do
				at -= 1
			end
			if not isName(at) then
				return nil
			elseif code(at - 1) ~= "." then
				return if code(at - 1) ~= ":" then kept[code(at) :: string] else nil
			end
			local name, root = code(at) :: string, at
			while code(root - 1) == "." do
				root -= 2
			end
			local first = code(root) or ""
			if kept[first] and string.sub(kept[first] :: string, 1, 1) == "&" then
				return kept[first]
			end
			return if NOT_STORED[name] or NOT_DATA[first] or aliases[first] or not isName(root) then nil else name
		end
		-- "&Doomed" for Components.Doomed, Doomed() or "Doomed".
		local function markOf(first: number, last: number): string
			if tokens[first].kind == "string" and first == last then
				return "&" .. tokens[first].value
			end
			local at = if code(last) == ")" and opens[last] then opens[last] - 1 else last
			local name = if isName(at) and (at == first or code(at - 1) == ".") then code(at) :: string else ""
			return if string.find(name, "^%u") then "&" .. name else ""
		end
		-- Does this function compare the owner of something with anybody?
		local function comparesOwner(): boolean
			for at = func.first, func.last do
				if code(at) == "==" or code(at) == "~=" then
					for near = math.max(func.first, at - 6), math.min(func.last, at + 6) do
						if isName(near) and hasWord(code(near) :: string, OWNER_WORDS) then
							return true
						end
					end
				end
			end
			return false
		end
		local function isChosen(at: number): Params?
			while at >= func.first do
				local value = code(at)
				if value == ")" or value == "]" then
					local open = opens[at]
					if not open then
						return nil
					end
					for inner = open + 1, at - 1 do
						if chosen[code(inner) or ""] and code(inner - 1) ~= "." and code(inner - 1) ~= ":" then
							return chosen[code(inner) :: string]
						end
					end
					at = open - 1
					if not isName(at) then
						return nil
					end
				elseif not isName(at) then
					return if value == "..." then chosen["..."] else nil
				elseif code(at - 1) == "." or code(at - 1) == ":" then
					at -= 2
				else
					return chosen[value :: string]
				end
			end
			return nil
		end

		local function isFilter(index: number): boolean
			local name = code(index) :: string
			if name == "FilterStringAsync" or string.find(name, "^GetNonChatStringFor") or string.find(name, "^GetChatForUser") then
				return true
			end
			return code(index + 1) == "(" and Follow.callHas(callAt(index), "filters", file, context)
		end

		-- Where the value that ends at `last` is kept: "nickname" for pet.nickname, "names[]" for names[player].
		-- "?2" means the function's second parameter says where: profile[key] = value
		local function keyOf(last: number, isWrite: boolean?): string?
			if code(last) == "]" then
				local open = opens[last]
				if not open then
					return nil
				end
				local inner = tokens[open + 1]
				if inner.kind == "string" and open + 2 == last then
					return if NOT_STORED[inner.value] then nil else inner.value
				end
				local param = if isWrite and skip == 0 and isName(open + 1) then table.find(func.params, code(open + 1) :: string) else nil
				if param and not Analysis.PLAYER_NAMES[string.lower(func.params[param])] and (open + 2 == last or code(open + 2) == "[") then
					return "?" .. param
				end
				local holder = code(open - 1)
				local made = if holder and code(open - 2) ~= "." then assigned[holder] else nil
				if code(open - 2) == "." and SHARED[code(open - 3) or ""] then
					return "_G." .. holder :: string .. "[]"
				elseif made and SHARED[code(made.first) or ""] and made.last == made.first + 2 then
					return "_G." .. code(made.last) :: string .. "[]" -- local titles = _G.Titles
				end
				return if isName(open - 1) then holder :: string .. "[]" else nil
			end
			local name = code(last)
			if name == "Value" and code(last - 1) == "." and nameEnding(last - 2) then
				return nameEnding(last - 2) :: string .. ".Value"
			elseif name and code(last - 1) == "." and SHARED[code(last - 2) or ""] then
				return "_G." .. name
			end
			return if name and isName(last) and code(last - 1) == "." and not NOT_STORED[name] then name else nil
		end

		local function getterKey(name: string?, method: string?): string
			return `(){name or ""}.{method or ""}`
		end
		-- Which arguments of a call come back out of it: "local amount = whole(count)".
		local function handsBack(index: number): { [number]: Follow.Back }
			local call = callAt(index)
			local records, exact = Follow.candidates(call, file, context)
			local record = records[1]
			if exact and #records == 1 and call.name == "new" and call.receiver then
				-- Request.new(player, raw) makes an object out of whatever the player sent.
				local all = {}
				for param in record.params do
					all[param] = record.back and record.back[param] or { text = "unknown", amount = false, done = {}, stored = {} }
				end
				return all
			elseif not exact or #records ~= 1 or not record.back then
				return {}
			end
			local shift = Follow.shiftOf(call, record)
			if shift == 0 then
				return record.back
			end
			local moved = {}
			for param, back in record.back do
				moved[param - shift] = back
			end
			return moved
		end

		local function classify(first: number, last: number): Known?
			local result: Known = { text = nil, amount = false, params = {}, stored = {}, through = {}, after = {}, names = {}, field = false }
			local joins, filtered, any = false, false, false
			last = math.min(last, #tokens)
			-- In "{ seller = player, blurb = text }" only blurb is what the player sent.
			local literal, parts: Set = nil, {}
			local opening = if code(first) == "{" then first elseif code(first) == "setmetatable" and code(first + 2) == "{" then first + 2 else nil
			if opening then
				literal = values(opening + 1, endOf(opening) - 1)
			end
			local function partsAt(index: number, whole: Set?): Set
				for _, range in literal or {} do
					if index >= range.first and index <= range.last then
						return if isName(range.first) and code(range.first + 1) == "=" then { [code(range.first) :: string] = true } else { ["*"] = true }
					end
				end
				return whole or { ["*"] = true }
			end
			local got = nil -- what a getter hands out, such as Mottos.get(player)
			-- The names and limits of the parts that didn't come from the player.
			local others: Set, otherDone: Set? = {}, nil
			-- For each bracket we are inside: can text, or an amount, come back out of it?
			local around: { { last: number, text: boolean, unknown: boolean, amount: boolean, done: Set, stored: Set?, isText: boolean?, asks: Call?, parts: Set? } } = {}
			-- Arguments that a helper hands back, so what goes in also comes out.
			local starts: { [number]: any } = {}
			for index = first, last do
				while #around > 0 and index >= around[#around].last do
					table.remove(around)
				end
				if starts[index] then
					table.insert(around, starts[index])
				end
				local value, token = code(index), tokens[index]
				local outer = around[#around] or { last = 0, text = true, unknown = true, amount = true, done = {} }
				if value == "(" or value == "[" then
					local caller = tokens[index - 1]
					local follows = index > first and caller ~= nil and ((caller.kind == "name" and not NOT_OPERANDS[caller.value]) or caller.value == ")" or caller.value == "]")
					local inner = { last = endOf(index), text = outer.text, unknown = outer.unknown, amount = outer.amount, done = outer.done, parts = outer.parts }
					if follows and value == "[" then
						inner.text, inner.unknown, inner.amount = false, false, false
					elseif follows then
						inner.unknown = outer.unknown and keepsText(index - 1)
						inner.amount = outer.amount and KEEPS_AMOUNT[caller.value] == true
						if caller.value == "min" or caller.value == "max" then
							inner.done = table.clone(outer.done)
							inner.done[if caller.value == "min" then "limit" else "sign"] = true
						end
						if caller.value == "tonumber" or caller.value == "type" or caller.value == "typeof" or LOOKS_UP[caller.value] then
							inner.text, inner.unknown = false, false
						end
						if value == "(" and caller.kind == "name" and not inner.unknown and not inner.amount and inner.last > index + 1 then
							local call = callAt(index - 1)
							if isEarly and call.module and not Follow.candidates(call, file, nil)[1] and #around < 6 then
								-- That script may not have been read yet, so ask later whether the value comes back out.
								for position, range in values(index + 1, inner.last - 1) do
									local asks = table.clone(call)
									asks.argument = position
									starts[range.first] = { last = range.last + 1, text = outer.text, unknown = outer.unknown, amount = outer.amount, done = outer.done, asks = asks }
								end
							end
							for position, given in handsBack(index - 1) do
								local range = values(index + 1, inner.last - 1)[position]
								if range then
									local done = table.clone(outer.done)
									for kind in given.done do
										done[kind] = true
									end
									starts[range.first] = {
										last = range.last + 1, text = outer.text, unknown = outer.unknown and given.text ~= nil, amount = outer.amount and given.amount,
										done = done, stored = given.stored, isText = given.text == "text", parts = given.parts,
									}
								end
							end
						end
					end
					table.insert(around, inner)
				end
				if isName(index) and code(index + 1) == "(" then
					if isFilter(index) then
						filtered = true
					elseif not keepsText(index) and not KEEPS_AMOUNT[value :: string] then
						local call = callAt(index)
						if not context then
							table.insert(result.through, call)
							table.insert(result.after, call)
						end
						local records, exact = Follow.candidates(call, file, context)
						for _, record in records do
							if record.leakLine then
								result.leak = { file = record.file, line = record.leakLine }
							end
						end
						-- "Mottos.get(player)" may hand out something that was stored earlier.
						local holder = call.receiver
						local isOther = if holder then holder == "self" or aliases[holder] ~= nil or madeBy[holder] ~= nil else call.module ~= nil
						local isGetter = if #records == 0 then isEarly and isOther and call.name ~= "new" else exact and #records == 1 and records[1].file == file and records[1].gives
						if isGetter and not LOOKS_UP[call.name] and not CONNECTS[call.name] and (outer.unknown or outer.amount) then
							got = got or { text = false, amount = false, stored = {} }
							got.text = got.text or outer.unknown
							got.amount = got.amount or outer.amount
							got.stored[getterKey(call.module or file.module, if call.receiver or #records == 1 then call.name else nil)] = true
						end
					end
				elseif isName(index) and string.find(value :: string, "^GetNonChatStringFor") then
					filtered = true
				end
				if value == ".." or value == "tostring" or value == "format" or token.joined then
					joins = true
				end
				local previous = code(index - 1)
				if (isName(index) or value == "...") and previous ~= "." and previous ~= ":" and previous ~= "#" and not (inTable[index] and code(index + 1) == "=") then
					local known = from[value :: string]
					local field, lastField, cursor = nil, nil, index
					while code(cursor + 1) == "." and isName(cursor + 2) do
						cursor += 2
						field = field or code(cursor)
						lastField = code(cursor)
						if known and Analysis.PLAYER_NAMES[string.lower(lastField :: string)] then
							known = nil -- request.player.Name comes from Roblox
						end
					end
					if known and next(known.params) and code(cursor + 1) == ":" and GIVES_PART[code(cursor + 2) or ""] and code(cursor + 3) == "(" and tokens[cursor + 4] and tokens[cursor + 4].kind == "string" and code(cursor + 5) == ")" then
						lastField = tokens[cursor + 4].value -- request:Get("amount")
						field = lastField
						cursor += 5
					elseif known and field and known.parts and not known.parts[field] then
						known = nil
					end
					-- The place this value may have been kept in earlier, if it isn't the parameter itself.
					local key: string? = nil
					local finish = cursor
					while code(finish + 1) == "[" and endOf(finish + 1) < last + 1 do
						finish = endOf(finish + 1)
						while code(finish + 1) == "." and isName(finish + 2) do
							finish += 2
						end
					end
					if value ~= "..." and not NOT_DATA[value :: string] and not functionNamed[value :: string] and not aliases[value :: string] or finish > index then
						local after = code(finish + 1)
						if after ~= "(" and (after ~= ":" or keepsText(finish + 2)) and not NOT_DATA[value :: string] then
							if finish > index then
								key = keyOf(finish)
							elseif not known and fills[value :: string] then
								key = value :: string .. "[]"
							elseif not known and topLocals[value :: string] and not declared[value :: string] then
								key = "$" .. value :: string
							end
						end
					end
					if not known and key then
						local plain = string.gsub(key, "[%[%]%$]", "")
						known = { text = if hasWord(plain, TEXT_WORDS) then "text" else "unknown", amount = true, params = {}, stored = {}, through = {}, after = {}, names = { [value :: string] = true }, field = true }
					end
					-- A comparison gives yes or no, not the value itself.
					local compared = code(finish + 1) == "==" or code(finish + 1) == "~=" or previous == "==" or previous == "~="
					if known and not compared then
						local path = value :: string
						for inner = index + 1, cursor do
							path ..= tokens[inner].value
						end
						local text = known.text
						if text and text ~= "text" and field then
							if OBJECT_FIELDS[lastField :: string] and types[value :: string] ~= "table" then
								text = nil
							elseif hasWord(field :: string, TEXT_WORDS) or hasWord(lastField :: string, TEXT_WORDS) then
								text = "text"
							end
						end
						if types[path] == "string" and text then
							text = "text"
						elseif types[path] == "number" or types[path] == "boolean" then
							text = nil
						end
						for name in known.names do
							if checks[name] and checks[name].listed then
								text = nil
							end
						end
						if known.cleaned and field and known.cleaned[field] == true then
							text = nil
						end
						if text == "text" and not outer.text or text == "unknown" and not outer.unknown then
							text = nil
						end
						-- "item.Price.Value" is only trustworthy if the item is a real object, not a table made to look like one.
						local sent = lastField == "Value" and next(known.params) ~= nil
						local real = sent and (objectAt[value :: string] or math.huge) < index
						local amount = known.amount and outer.amount and not real and code(cursor + 1) ~= ":" and (code(cursor + 1) ~= "[" or key ~= nil)
						if text or amount then
							any = true
							if text and outer.isText then
								text = "text"
							end
							for stored in outer.stored or {} do
								result.stored[stored] = true
							end
							if outer.asks and (amount or text ~= "text") then
								local asks = table.clone(outer.asks)
								asks.certain = text == "text"
								table.insert(result.through, asks)
								table.insert(result.after, asks)
							end
							result.text = if text == "text" or result.text == "text" then "text" else text or result.text
							if next(known.params) then
								-- Which parts of the table the player sent: action.name is "name", and "*" is all of it.
								result.fields = result.fields or {}
								local all = if known.fields and not (known.fields["*"] and field) then known.fields else { [if field and code(cursor + 1) ~= "[" then field else "*"] = true }
								for part in all do
									(result.fields :: Set)[part] = true
								end
								if known.cleaned and not field then
									result.cleaned = known.cleaned
								end
							end
							if text and next(known.params) then
								local given = if known.given and text == "text" and not (known.text == "text" and known.given ~= "text") then "text" else known.given
								result.given = if given == "text" or result.given == "text" then "text" else given or result.given
							end
							result.amount = result.amount or amount
							result.sent = result.sent or known.sent or (amount and sent)
							result.leak = result.leak or known.leak
							if next(known.params) then
								for part in partsAt(index, if outer.parts then outer.parts elseif not field and code(cursor + 1) ~= "[" then known.parts else nil) do
									parts[part] = true
								end
							end
							if amount then
								-- Only keep a limit that covers every part of what the player sent.
								local isGiven = known.counts == true and next(known.params) ~= nil
								local before = if isGiven then result.done else otherDone
								local done = {}
								for _, kind in { "limit", "sign" } do
									local has = outer.done[kind] or (known.done ~= nil and known.done[kind])
									done[kind] = if has and (before == nil or before[kind]) then true else nil
								end
								if isGiven then
									result.done, result.counts = done, true
								else
									otherDone = done
								end
							end
							result.field = result.field or known.field or field ~= nil or code(cursor + 1) == "["
							for param in known.params do
								result.params[param] = true
							end
							for stored in known.stored do
								result.stored[stored] = true
							end
							if key then
								result.stored[key] = true
							end
							table.move(known.through, 1, #known.through, #result.through + 1, result.through)
							if not key then
								table.move(known.after, 1, #known.after, #result.after + 1, result.after)
							end
							for name in known.names do
								(if next(known.params) then result.names else others)[name] = true
							end
						end
					end
				end
			end
			result.parts = if next(parts) and not parts["*"] then parts else nil
			if not next(result.params) then
				result.names, result.done = others, otherDone
			end
			if got and not next(result.params) then
				-- Only when the player's own input isn't in there too, because that says more.
				any = true
				result.text = result.text or (if got.text then "unknown" else nil)
				result.amount = result.amount or got.amount
				result.done = {}
				for stored in got.stored do
					result.stored[stored] = true
				end
				table.clear(result.after)
			end
			if filtered then
				result.text, result.given = nil, nil
				result.amount, result.counts = false, false
			elseif result.text and joins then
				result.text = "text"
				result.given = if result.given then "text" else nil
			end
			return if any and (result.text or result.amount) then result else nil
		end

		local function checksOf(known: Known, index: number): Set
			local all = table.clone(known.done or {})
			for name in known.names do
				for kind in checks[name] or {} do
					if kind == "open" then
						all.open = if checks[name].closed then nil else (checks[name] :: any).open
					elseif kind ~= "object" or (objectAt[name] or 0) < index then
						all[kind] = true
					end
				end
			end
			return all
		end
		local function show(index: number, known: Known)
			table.insert(found.shows, { index = index, known = known })
		end
		local function amount(index: number, known: Known, need: string, keyed: boolean?)
			need = if known.sent then "object" else need
			if known.amount and not checksOf(known, index)[need] then
				table.insert(found.amounts, { index = index, known = known, need = need, keyed = keyed == true })
			end
		end
		local function store(index: number, key: string?, known: Known?)
			if key and known and next(known.params) then
				local plain = string.gsub(key, "[%[%]%$]", "")
				if known.text == "unknown" and hasWord(plain, TEXT_WORDS) then
					known = table.clone(known)
					known.text = "text"
				end
				table.insert(found.stores, { index = index, key = key, known = known, checks = checksOf(known, index) })
			end
		end
		-- Something the player picked is put away: { target = structure } or job.target = structure
		local function keep(index: number, key: string?, last: number)
			local picked = isChosen(last)
			if picked and key and code(last) ~= ")" then
				local root = last
				while code(root - 1) == "." do
					root -= 2
				end
				table.insert(found.keeps, { index = index, key = key, params = picked, checks = if isOwned(code(root) or "", index) then { owner = true } else {} })
			end
		end
		-- "if count > self.left then return end": is this amount compared with the thing it is taken from?
		local function isBalance(known: Known, balance: string): boolean
			for at = func.first, func.last do
				local value = code(at)
				if value == "<" or value == ">" or value == "<=" or value == ">=" then
					local sides = { { false, false }, { false, false } }
					for side, step in { -1, 1 } do
						local cursor = at + step
						while cursor > func.first and cursor < func.last and not (isName(cursor) and NOT_OPERANDS[code(cursor) :: string] and code(cursor) ~= "or") and math.abs(cursor - at) < 14 do
							local name = if isName(cursor) then code(cursor) :: string else ""
							sides[side][1] = sides[side][1] or known.names[name] == true
							sides[side][2] = sides[side][2] or name == balance
							cursor += step
						end
					end
					if (sides[1][1] and sides[2][2]) or (sides[1][2] and sides[2][1]) then
						return true
					end
				end
			end
			return false
		end
		-- Is this name inside a smaller function that ends before the script checks that it worked?
		local function mayKeepOld(index: number): boolean
			local inner = nil
			for _, other in functions do
				if other.start > func.start and other.start < index and other.last > index then
					inner = other
				end
			end
			if not inner or not runsInPlace(inner) then
				return false
			end
			for cursor = inner.last + 1, math.min(inner.last + 30, func.last) do
				if code(cursor) == "return" then
					return code(cursor - 1) ~= "then" and tokens[cursor - 1].kind ~= "string" and code(cursor - 1) ~= ")"
				end
			end
			return true
		end

		local index = func.first - 1
		while index < func.last do
			index += 1
			if isMain and functionAt[index] then
				index = functionAt[index].last
				continue
			end
			local value = code(index)
			if value == "=" and inTable[index] then
				-- create("TextLabel", { Text = text }) or table.insert(queue, { message = text })
				local range = if isName(index - 1) or code(index - 1) == "]" then values(index + 1, func.last)[1] else nil
				local known = if range then classify(range.first, range.last) else nil
				if range and isName(index - 1) and not NOT_STORED[code(index - 1) :: string] then
					keep(index, code(index - 1), range.last)
				end
				if known then
					local name = code(index - 1)
					if known.amount and isName(index - 1) and Analysis.isMoney(name :: string) then
						-- { coins = state.coins + action.amount }
						for at = range.first + 1, range.last - 1 do
							if code(at) == name and code(at - 1) == "." and (code(at + 1) == "+" or code(at + 1) == "-") then
								amount(index, known, if code(at + 1) == "-" then "sign" else "limit")
								break
							end
						end
					elseif known.amount and name == "]" and opens[index - 1] and file.module and (hasWord(file.module, WALLET_WORDS) or Analysis.isMoney(file.module)) then
						-- In a script about wallets: { [action.userId] = state[action.userId] + worth }
						local first = opens[index - 1] :: number
						for at = range.first + 1, range.last - 1 do
							if code(at) == "]" and opens[at] and at - (opens[at] :: number) == index - 1 - first and (code(at + 1) == "+" or code(at + 1) == "-") then
								local same = true
								for step = 1, index - 2 - first do
									same = same and code(first + step) == code((opens[at] :: number) + step)
								end
								if same then
									amount(index, known, if code(at + 1) == "-" then "sign" else "limit")
									break
								end
							end
						end
					end
					if name == "Text" and known.text == "text" then
						show(index, known)
					elseif name ~= "]" and not NOT_STORED[name :: string] then
						store(index, name, known)
					end
				end
			elseif value == "=" or value == "..=" or value == "+=" or value == "-=" or value == "*=" then
				-- Find every name on the left, so "local a, b = x, y" is matched up correctly.
				local targets, cursor = { index - 1 }, index - 1
				while isName(cursor) and code(cursor - 1) == "," and isName(cursor - 2) do
					cursor -= 2
					table.insert(targets, 1, cursor)
				end
				local isLocal = code(targets[1] - 1) == "local"
				local ranges = values(index + 1, func.last)
				local adds = value == "+=" or value == "-=" or value == "*="
				for position, target in targets do
					local range = ranges[math.min(position, #ranges)]
					local known = if range then classify(range.first, range.last) else nil
					-- With "local player, text = ..." the first one is the player Roblox passes in.
					if range and code(range.first) == "..." and range.first == range.last and func.params[1] == "..." and position == 1 and skip > 0 then
						known = nil
					end
					local open = if code(target) == "]" then opens[target] else nil
					if open or code(target - 1) == "." then
						-- A property: label.Text, label["Text"] or data[stat].
						local inner = if open then tokens[open + 1] else nil
						local name = if inner then (if inner.kind == "string" and open + 2 == target then inner.value else "") else code(target) :: string
						if range and not open and value == "=" and (name == "Value" or not NOT_STORED[name]) then
							keep(index, if name == "Value" then keyOf(target) else name, range.last)
						end
						if name == "Value" and not open and isName(target - 2) and code(target - 3) ~= "." and chosen[code(target - 2) :: string] then
							table.insert(found.values, { index = index, params = chosen[code(target - 2) :: string] })
						end
						-- "action.name = Filter.clean(action.name)" makes only that part safe.
						local owner = if not open and code(target - 1) == "." and code(target - 3) ~= "." then from[code(target - 2) or ""] else nil
						if owner and value == "=" and next(owner.params) and hasWord(name, TEXT_WORDS) then
							local part = table.clone(owner :: any)
							part.cleaned = table.clone(owner.cleaned or {})
							part.cleaned[name] = if not known or not known.given then true elseif #known.through > 0 then known.through else nil
							from[code(target - 2) :: string] = part
						end
						if known and value == "=" and next(known.params) then
							-- "self.fields[key] = value" puts it in a table that was made here.
							local at, part = target, "*"
							while code(at) == "]" and opens[at] or isName(at) and code(at - 1) == "." do
								part = if code(at) == "]" then "*" else code(at) :: string
								at = if code(at) == "]" then opens[at] - 1 else at - 2
							end
							local holder = code(at) or ""
							local before = from[holder]
							if madeHere[holder] and (not before or next(before.params) and #known.through == 0 and #before.through == 0) then
								local whole = table.clone((before or known) :: any)
								if before then
									whole.params = table.clone(before.params)
									for param in known.params do
										whole.params[param] = true
									end
									whole.text, whole.given = before.text or known.text, before.given or known.given
									whole.amount, whole.counts = before.amount or known.amount, before.counts or known.counts
									whole.done = nil
								end
								whole.names, whole.field, whole.fields = { [holder] = true }, true, { ["*"] = true }
								whole.parts = if before and not before.parts then nil else table.clone(if before then before.parts :: Set else {})
								if whole.parts and part ~= "*" then
									whole.parts[part] = true
								else
									whole.parts = nil
								end
								from[holder] = whole
							end
						end
						if known and not adds then
							if (name == "Text" and known.text) or ((name == "Value" or name == "DisplayName") and known.text == "text") then
								show(index, known)
							else
								store(index, keyOf(target, true), known)
							end
						end
						if known and known.amount and value ~= "..=" then
							local money = name == "Health" or Analysis.isMoney(name)
							local keyed = false
							if open then
								money = money or pathIsMoney(open - 1) or (adds and skip > 0 and chosen[code(open + 1) or ""] ~= nil)
								-- "profile[key] = profile[key] + amount" is about money if the caller says so.
								if not money and isName(open + 1) and open + 2 == target and table.find(func.params, code(open + 1) :: string) then
									money, keyed = skip == 0, true
								end
							elseif name == "Value" then
								money = money or pathIsMoney(target - 1)
							end
							local takesAway = value == "-="
							for at = range.first, range.last do
								takesAway = takesAway or (code(at) == "-" and from[code(at + 1) or ""] ~= nil)
							end
							if not money and takesAway then
								money = isBalance(known, (if open then code(open - 1) else name) or "")
							end
							if money then
								amount(index, known, if takesAway then "sign" else "limit", keyed)
							end
						end
						if name == "Health" and not open and isChosen(target - 2) then
							table.insert(found.hits, { index = index, params = isChosen(target - 2) })
						elseif name == "Parent" and not open and range and (isChosen(target - 2) or keptAs(target - 2)) then
							local isBackpack = false
							for at = range.first, range.last do
								local place = tokens[at].value
								isBackpack = isBackpack or place == "Backpack" or place == "StarterGear" or (isName(at) and (string.lower(place) == "backpack" or paths[place] == "Backpack"))
							end
							if isBackpack then
								table.insert(found.items, { index = index, params = isChosen(target - 2) or {}, key = keptAs(target - 2) })
							end
						end
					elseif isName(target) then
						local name = code(target) :: string
						if value == "=" then
							local before = from[name]
							madeHere[name] = isLocal and range ~= nil and (code(range.first) == "{" or code(range.first) == "setmetatable") or nil
							if isLocal then
								declared[name] = true
							elseif topLocals[name] and not declared[name] then
								store(index, "$" .. name, known)
							end
							if known then
								-- What the code checks about the new name counts for this value as well.
								known = table.clone(known :: any)
								known.names = table.clone(known.names)
								known.names[name] = true
							end
							if known or not (before and before.text and mayKeepOld(index)) then
								from[name] = known
							end
							chosen[name] = if range then isChosen(range.last) else nil
							kept[name] = if range then keptAs(range.last) else nil
						elseif known and not from[name] then
							from[name] = known
						end
					end
				end
			elseif value == "for" and isName(index) then
				-- "for _, line in data.lines do": what comes out is still player input.
				local cursor, names = index + 1, {}
				while isName(cursor) and code(cursor) ~= "in" do
					table.insert(names, code(cursor) :: string)
					cursor += if code(cursor + 1) == "," then 2 else 1
				end
				if code(cursor) == "in" then
					local last = cursor + 1
					while last < func.last and code(last + 1) ~= "do" do
						last += 1
					end
					local known = classify(cursor + 1, last)
					local picked = isChosen(last)
					local open, marks = if code(last) == ")" then opens[last] else nil, ""
					if open and isName(open - 1) and LOOKS_FOR[string.lower(code(open - 1) :: string)] then
						for _, range in values(open + 1, last - 1) do
							marks ..= markOf(range.first, range.last)
						end
						picked = nil
					end
					for _, name in names do
						declared[name] = true
						chosen[name] = picked
						kept[name] = if marks ~= "" then marks else nil
						from[name] = if known then { text = known.text, given = known.given, amount = known.amount, counts = known.counts, params = known.params, stored = known.stored, through = known.through, after = known.after, names = known.names, field = true } else nil
					end
				end
			elseif value == "return" and not isMain and (skip == 0 or func.record.own.filters) then
				local range = values(index + 1, func.last)[1]
				local known = if range then classify(range.first, range.last) else nil
				local asks = false
				for _, call in if known then known.through else {} do
					asks = asks or call.argument ~= nil
				end
				if known and skip == 0 and returnsFrom[index] == func and next(known.stored) then
					func.record.gives = true
					for stored in known.stored do
						file.readers[stored] = file.readers[stored] or {}
						table.insert(file.readers[stored], { file = file, kind = "return", need = "", line = tokens[index].line, through = known.after, key = getterKey(module, if file.whole == func.record then nil else func.name) })
					end
				end
				if known and skip == 0 and not asks and returnsFrom[index] == func then
					local back = func.record.back or {}
					func.record.back = back
					local done = checksOf(known, index)
					for param in known.params do
						local before = back[param]
						if before then
							for kind in before.done do
								before.done[kind] = done[kind]
							end
							before.text = if before.text == "text" then "text" else known.given or before.text
							before.amount = before.amount or known.counts == true
							if before.parts and known.parts then
								before.parts = table.clone(before.parts)
								for part in known.parts do
									before.parts[part] = true
								end
							else
								before.parts = nil
							end
						else
							back[param] = { text = known.given, amount = known.counts == true, done = { sign = done.sign, limit = done.limit }, stored = table.clone(known.stored), parts = known.parts }
						end
					end
				end
				-- "if not ok then return text end": the filter failed, so the raw text comes out.
				if func.record.own.filters and not func.record.leakLine and known and known.text and next(known.params) then
					local isEmptyCheck = false
					if code(index - 1) == "then" then
						for back = index - 1, math.max(func.first, index - 20), -1 do
							isEmptyCheck = isEmptyCheck or code(back) == "#" or (tokens[back].kind == "string")
							if code(back) == "if" then
								break
							end
						end
					end
					if not isEmptyCheck then
						func.record.leakLine = tokens[index].line
					end
				end
			elseif (isName(index) and not functionAt[index - 1] and code(index - 1) ~= "function" or value == "]" and opens[index] and isName(opens[index] - 1)) and code(index + 1) == "(" then
				local arguments = values(index + 2, endOf(index + 1) - 1)
				local isMethod = code(index - 1) == ":"
				local deleted = nil
				if isMethod and DELETES[value :: string] and isName(index - 2) and code(index - 3) ~= "." then
					deleted = code(index - 2)
				elseif isMethod and value == "AddItem" and arguments[1] and arguments[1].first == arguments[1].last then
					deleted = code(arguments[1].first)
				end
				if deleted and chosen[deleted] and not isOwned(deleted, index) and table.find(func.params, deleted) then
					table.insert(found.deletes, { index = index, params = chosen[deleted] })
				elseif isMethod and DELETES[value :: string] then
					local key = keptAs(index - 2)
					local isMark = key ~= nil and string.sub(key, 1, 1) == "&"
					if key and not (if isMark then comparesOwner() else func.record.own.owner) and not (isName(index - 2) and isOwned(code(index - 2) :: string, index)) then
						table.insert(found.deletes, { index = index, params = {}, key = key })
					end
				end
				if isMethod and value == "Kick" and isChosen(index - 2) then
					table.insert(found.kicks, { index = index, params = isChosen(index - 2), key = keptAs(index - 2) })
				elseif isMethod and value == "Kick" and keptAs(index - 2) then
					table.insert(found.kicks, { index = index, params = {}, key = keptAs(index - 2) })
				elseif isMethod and value == "BanAsync" then
					local picked: Params? = nil
					for at = index + 2, endOf(index + 1) do
						picked = picked or (if isName(at) then chosen[code(at) :: string] else nil)
					end
					table.insert(found.kicks, { index = index, params = picked })
				elseif isMethod and value == "TakeDamage" then
					local picked, key = isChosen(index - 2), keptAs(index - 2)
					if picked or key and string.sub(key, 1, 1) == "&" then
						table.insert(found.hits, { index = index, params = picked or {}, key = if picked then nil else key })
					end
				end
				if isMethod and MARKS[string.lower(value :: string)] and #arguments >= 2 then
					local first = arguments[1]
					local picked = isChosen(first.last)
					for position = 2, if picked then #arguments else 0 do
						local mark = markOf(arguments[position].first, arguments[position].last)
						if mark ~= "" then
							local root = first.last
							while code(root - 1) == "." do
								root -= 2
							end
							table.insert(found.keeps, { index = index, key = mark, params = picked :: Params, checks = if isOwned(code(root) or "", index) then { owner = true } else {} })
						end
					end
				end
				if isMethod and (value == "FireAllClients" or value == "FireClient" or value == "SetAttribute") then
					local first = if value == "FireAllClients" then 1 else 2
					-- Sending a player's own text back to them is fine.
					local toSelf = value == "FireClient" and arguments[1] and arguments[1].first == arguments[1].last and code(arguments[1].first) == func.params[1]
					for position = first, #arguments do
						local known = classify(arguments[position].first, arguments[position].last)
						-- What goes through a remote called "chat" is almost certainly text, whatever its name.
						local isChat = value ~= "SetAttribute" and isName(index - 2) and hasWord(code(index - 2) :: string, { "chat", "message" })
						if known and (known.text == "text" or (known.text and (isChat or not next(known.params)))) and not toSelf then
							show(index, known)
						elseif known and known.text and (next(known.stored) or (skip == 0 and value == "FireAllClients")) and not toSelf then
							-- It isn't clear that this is text, unless some script stores or sends text here.
							table.insert(found.shows, { index = index, known = known, maybe = true })
						end
						local attribute = tokens[index + 2]
						if known and value == "SetAttribute" then
							if attribute.kind == "string" and Analysis.isMoney(attribute.value) then
								amount(index, known, "limit")
							elseif skip == 0 and isName(index + 2) and code(index + 3) == "," and table.find(func.params, code(index + 2) :: string) then
								amount(index, known, "limit", true)
							end
						end
					end
				elseif isMethod and value == "TakeDamage" and arguments[1] then
					local known = classify(arguments[1].first, arguments[1].last)
					if known then
						amount(index, known, "limit")
					end
				elseif value == "insert" and code(index - 2) == "table" and #arguments >= 2 then
					local last = arguments[1].last
					store(index, if isName(last) then code(last) :: string .. "[]" else nil, classify(arguments[#arguments].first, arguments[#arguments].last))
				elseif not keepsText(index) then
					local call = callAt(index)
					for position, range in arguments do
						local known = classify(range.first, range.last)
						-- "..." fills this argument and the ones after it. The first is the player if it comes from Roblox.
						local isRest = code(range.first) == "..." and range.first == range.last
						local start = if isRest and func.params[1] == "..." and skip > 0 then position + 1 else position
						local finish = if isRest then position + 6 else position
						if known then
							for argument = start, finish do
								table.insert(found.passes, { index = index, call = call, argument = argument, known = known, checks = checksOf(known, index) })
							end
						end
						local picked = isChosen(range.last)
						if picked then
							local root = range.last
							while code(root - 1) == "." do
								root -= 2
							end
							local proof = checks[code(root) or ""] or {}
							if not proof.owner and isOwned(code(root) or "", index) then
								proof = table.clone(proof)
								proof.owner = true
							end
							for argument = start, finish do
								table.insert(found.picks, { index = index, call = call, argument = argument, params = picked, checks = proof })
							end
						end
					end
				end
			end
		end
		found.cleaned = if func.params[1] and from[func.params[1]] then (from[func.params[1]] :: any).cleaned else nil
		return found
	end

	return script
end

-- Fills in what each function does with its parameters, so other functions can ask.
function Analysis.recordFlows(script, context: Context?, isEarly: boolean?)
	local file: File = script.file
	local function read(sink, kind: string, need: string)
		for key in sink.known.stored do
			file.readers[key] = file.readers[key] or {}
			table.insert(file.readers[key], { file = file, kind = kind, need = need, line = script.tokens[sink.index].line, through = sink.known.after })
		end
	end
	-- Middleware of a store: function(nextDispatch) return function(action) ... end end
	local isMiddleware = false
	for _, func in script.functions do
		local first = string.lower(func.params[1] or "")
		isMiddleware = isMiddleware or string.find(first, "^_?next") ~= nil or first == "dispatch"
	end
	local function eachFunc(func)
		local record: Record = func.record
		local function finish(kind: string, params, need: string, index: number, keyed: boolean, through, maybe: boolean?, fields)
			for param in params or {} do
				record.ends[kind] = record.ends[kind] or {}
				record.ends[kind][param] = record.ends[kind][param] or {}
				table.insert(record.ends[kind][param], { need = need, line = script.tokens[index].line, keyed = keyed, through = through, maybe = maybe, fields = fields })
			end
		end
		local found = script.trace(func, 0, context, isEarly)
		for part, how in if isMiddleware and found.cleaned then found.cleaned else {} do
			file.cleans[part] = how
		end
		for _, sink in found.shows do
			finish("text", sink.known.params, "text", sink.index, false, sink.known.through, sink.maybe, sink.known.fields)
			read(sink, "text", "text")
		end
		for _, sink in found.amounts do
			finish("amount", if sink.known.counts then sink.known.params else nil, sink.need, sink.index, sink.keyed, sink.known.through, nil, sink.known.fields)
			if not sink.keyed then
				read(sink, "amount", sink.need)
			end
		end
		for kind, list in { hit = found.hits, kick = found.kicks, item = found.items, delete = found.deletes, value = found.values } do
			for _, sink in list do
				local need = if kind == "delete" then "owner" else kind
				finish(kind, sink.params, need, sink.index, false, nil)
				local keys = {}
				for mark in string.gmatch(sink.key or "", "&[^&]+") do
					table.insert(keys, mark)
				end
				if sink.key and #keys == 0 then
					keys = { sink.key }
				end
				for _, key in keys do
					file.readers[key] = file.readers[key] or {}
					table.insert(file.readers[key], { file = file, kind = kind, need = need, line = script.tokens[sink.index].line, through = nil, record = record })
				end
			end
		end
		local function keyParam(key: string): number?
			return tonumber(string.match(key, "^%?(%d+)$"))
		end
		for _, item in found.keeps do
			for param in item.params do
				table.insert(record.stores, { key = item.key, param = param, kind = "pick", line = script.tokens[item.index].line, checks = item.checks })
			end
		end
		for _, pass in found.passes do
			for key in pass.known.stored do
				file.readers[key] = file.readers[key] or {}
				table.insert(file.readers[key], { file = file, kind = "pass", need = "", line = script.tokens[pass.index].line, through = pass.known.after, call = pass.call, argument = pass.argument, text = pass.known.text ~= nil, certain = pass.known.text == "text", amount = pass.known.amount, checks = pass.checks })
			end
			for param in pass.known.params do
				for _, kind in { "text", "amount" } do
					if (kind == "text" and pass.known.given) or (kind == "amount" and pass.known.counts) then
						table.insert(record.passes, { call = pass.call, argument = pass.argument, param = param, kind = kind, line = script.tokens[pass.index].line, checks = pass.checks, through = pass.known.through, certain = kind == "text" and pass.known.given == "text", fields = pass.known.fields, cleaned = pass.known.cleaned })
					end
				end
			end
		end
		for _, pass in found.picks do
			for param in pass.params do
				table.insert(record.passes, { call = pass.call, argument = pass.argument, param = param, kind = "pick", line = script.tokens[pass.index].line, checks = pass.checks })
			end
		end
		for _, store in found.stores do
			for param in store.known.params do
				-- "blurb = Tidy.clean(raw)" is text if it turns out that Tidy.clean works on text.
				local unsure = false
				for _, call in store.known.through do
					unsure = unsure or (call.argument ~= nil and store.known.text == "unknown" and not keyParam(store.key))
				end
				for _, kind in { "text", "amount" } do
					if (kind == "text" and (store.known.text == "text" or (store.known.text and keyParam(store.key)) or unsure)) or (kind == "amount" and store.known.counts) then
						table.insert(record.stores, { unsure = unsure and kind == "text", key = store.key, keyParam = keyParam(store.key), param = param, kind = kind, line = script.tokens[store.index].line, checks = store.checks, through = store.known.through, fields = store.known.fields })
					end
				end
			end
		end
	end
	for _, func in script.functions do
		eachFunc(func)
		-- A filter that can hand back the raw text can't be trusted.
		if func.record.leakLine then
			func.record.own.filters = nil
		end
	end
	eachFunc(script.main)
end

local function addAll(into: { [string]: { any } }, from: { [string]: { any } })
	for key, list in from do
		into[key] = into[key] or {}
		table.move(list, 1, #list, #into[key] + 1, into[key])
	end
end

-- Remembers a script's functions so checks in other scripts can follow calls into it.
function Analysis.collect(source: string, context: Context, module: string?, where: string?, target: any)
	local script = Analysis.analyze(source, module, where, target)
	Analysis.recordFlows(script, nil, true)
	script.findGuards(nil)
	local file: File = script.file
	for _, func in script.functions do
		local record: Record = func.record
		-- Functions that change a store: function(state, action).
		local first = string.lower(func.params[1] or "")
		if #func.params >= 2 and (first == "state" or first == "_state") then
			record.slice = script.mentions.createProducer and script.inTable[func.start] == true
			file.reduces = true
			table.insert(context.reducers, record)
		end
		if func.name then
			context.byName[func.name] = context.byName[func.name] or {}
			table.insert(context.byName[func.name], record)
			if SHARED[func.owner or ""] then
				local all = context.byModule._G or {}
				context.byModule._G = all
				all[func.name] = all[func.name] or {}
				table.insert(all[func.name], record)
			end
			if module then
				local names = context.byModule[module] or {}
				context.byModule[module] = names
				names[func.name] = names[func.name] or {}
				table.insert(names[func.name], record)
			end
		end
		if record.registers and func.name then
			context.registrars[func.name] = true
		end
	end
	if module then
		context.files[module] = context.files[module] or {}
		table.insert(context.files[module], file)
		if context.byModule[module] then
			context.lowerNames[string.lower(module)] = module
		end
	end
	addAll(context.listeners, file.listeners)
	addAll(context.readers, file.readers)
	for name in file.requires do
		context.required[name] = true
	end
	for part, how in file.cleans do
		context.cleaned[part] = { how = how, file = file }
	end
	for _, name in { "Subscribe", "subscribe", "changed", "Changed", "GetState", "getState", "useSelector", "useRootSelector", "observe" } do
		file.watches = file.watches or script.mentions[name] == true
	end
	for base in file.extends do
		context.children[base] = context.children[base] or {}
		table.insert(context.children[base], file)
	end
	for name in script.guardedNames do
		context.protected[name] = true
	end
	context.safe = nil
	-- Lines that use a DataStore without catching errors on the spot.
	for index = 1, if script.mentions.GetDataStore or script.mentions.GetOrderedDataStore then #script.tokens else 0 do
		if STORE_CALLS[script.code(index) or ""] and script.code(index - 1) == ":" and script.code(index + 1) == "(" then
			local inner = nil
			for _, func in script.functions do
				if index >= func.first and index <= func.last then
					inner = func
				end
			end
			if inner and inner.name then
				inner.record.rawLine = script.tokens[index].line
			end
		end
	end
	script.eachGiven(function(index: number, range, count: number, func)
		local call: Call = script.callAt(index)
		local catches = call.name == "pcall" or call.name == "xpcall"
		if catches or call.module or not call.receiver then
			local list = context.handed[call.name] or {}
			context.handed[call.name] = list
			table.insert(list, { call = if catches then nil else call, given = if func then nil else script.callAt(range.last), record = if func then func.record else nil, file = file })
		end
		-- Router.use(function(player) ... end) runs before every handler of that router.
		local lower = string.lower(call.name)
		if call.module and call.receiver and (count == 1 or string.find(lower, "^use") or string.find(lower, "middleware") or string.find(lower, "^before")) then
			local list = context.before[call.module] or {}
			context.before[call.module] = list
			table.insert(list, { record = if func then func.record else nil, call = if func then nil else script.callAt(range.last), file = file })
		end
	end)
	-- "if command.Permission and not isAllowed(player, command.Permission)": commands without it are open to all.
	local function learnGate(func, command: string)
		local field = nil
		for index = func.first, func.last do
			if script.code(index) == command and script.code(index + 1) == "." and script.isName(index + 2) and hasWord(script.code(index + 2) :: string, ADMIN_WORDS) then
				field = script.code(index + 2)
			end
		end
		context.dispatchField = field or context.dispatchField
		context.dispatchChecked = context.dispatchChecked or (field == nil and func.record.own.admin == true)
	end
	if script.loadsInLoop then
		-- "commands[name].run(player, ...)": remember which functions this runs in the scripts it loaded.
		context.dispatchLimited = context.dispatchLimited or (file.limited and file.hearsPlayers)
		for _, func in script.functions do
			local player = func.params[1]
			local isPlayer = player ~= nil and (file.hearsPlayers or COMMANDERS[string.lower(player)] == true or Analysis.PLAYER_NAMES[string.lower(player)] == true)
			for index = func.first, if isPlayer then func.last else 0 do
				if script.code(index) == "," and script.code(index + 1) == player and script.code(index - 2) == "." and script.code(index - 4) == "(" and (script.code(index - 5) == "pcall" or script.code(index - 5) == "xpcall") then
					context.dispatched[script.code(index - 1) or ""] = true -- pcall(command.Run, player, ...)
					learnGate(func, script.code(index - 3) :: string)
				elseif script.code(index) == "(" and script.code(index + 1) == player and (file.hearsPlayers or script.code(index - 2) == "." and script.code(index - 3) ~= "self" and not script.aliases[script.code(index - 3) or ""]) then
					if script.code(index - 2) == "." then
						learnGate(func, script.code(index - 3) :: string)
					end
					local callee = script.code(index - 1)
					local direct = callee == "]" or (script.isName(index - 1) and script.code(index - 2) ~= "." and script.code(index - 2) ~= ":" and not script.functionNamed[callee])
					context.dispatched[if direct then "*" else callee or ""] = true
				end
			end
		end
	end
	for index, token in script.tokens do
		if token.kind == "name" and script.code(index + 1) == (if token.value == "BindToClose" then "(" else ":") then
			context.closes = context.closes or token.value == "BindToClose"
			context.leaves = context.leaves or token.value == "PlayerRemoving"
		end
	end
	return script
end

return Analysis
end)()

local HiddenModule = (function()
-- Finds code that someone may have hidden on purpose, such as a back door in a free model.

local Follow = FollowModule

local Hidden = {}

local MANY_CODES = 40
local LONG_GAP, TALL_GAP = 120, 80
local LONG_TEXT = 800
local BIG_NUMBER = 1000
local LOADERS = { LoadAsset = true, LoadAssetVersion = true, GetObjects = true, LoadAssetAsync = true }

function Hidden.check(script, source: string, context, report: (string, number) -> ())
	local tokens, code, isName, endOf = script.tokens, script.code, script.isName, script.endOf

	-- Names that hold an asset number, a list of them, or "require" itself.
	local numbers, lists, requires = {}, {}, { require = true }
	local function isNumberValue(first: number, last: number): boolean
		local found = false
		for index = first, last do
			local token = tokens[index]
			if token.kind == "number" then
				found = found or (tonumber(token.value) or 0) >= BIG_NUMBER
			elseif token.value == "tonumber" or token.value == "GetAttribute" then
				return true
			elseif token.value == "script" or token.value == "." or token.value == ":" then
				continue
			elseif token.kind ~= "symbol" then
				return false
			end
		end
		return found
	end
	for index = 1, #tokens do
		if code(index) == "=" and isName(index - 1) then
			local name = code(index - 1) :: string
			local range = script.values(index + 1, #tokens)[1]
			if range then
				if code(range.first) == "require" and range.first == range.last then
					requires[name] = true
				elseif code(range.first) == "{" then
					if range.last > range.first + 1 and isNumberValue(range.first + 1, range.last - 1) then
						lists[name] = true
					end
				elseif isNumberValue(range.first, range.last) then
					numbers[name] = true
				end
			end
		end
	end

	-- Is this what "require" would need to load something from outside the game?
	local function isAssetNumber(first: number, last: number): boolean
		while code(first) == "(" and endOf(first) == last do
			first, last = first + 1, last - 1
		end
		local index = first
		while index <= last do
			local token, value = tokens[index], code(index)
			if token.kind == "number" or value == "tonumber" or value == "GetAttribute" then
				return true
			elseif value == "(" or value == "[" then
				index = endOf(index)
			end
			index += 1
		end
		if isName(last) then
			local name = code(last) :: string
			return numbers[name] == true or (name == "Value" and context ~= nil and context.numbers[code(last - 2) or ""] == true)
		end
		if code(last) == ")" and script.opens[last] and isName(script.opens[last] - 1) and script.opens[last] > first then
			-- require(join(parts)), where "join" ends with: return tonumber(...)
			local records, exact = Follow.candidates(script.callAt(script.opens[last] - 1), script.file, context)
			return exact and records[1] ~= nil and records[1].own.number == true
		end
		return isName(first) and code(first + 1) == "[" and lists[code(first) :: string] == true
	end

	-- Roblox's own way to run a script in parallel is to copy it into Actors.
	local runsParallel = false
	for index = 1, #tokens do
		runsParallel = runsParallel or code(index) == "GetActor"
	end

	local lookalikes, lookalikeCount = {}, 0
	local run, runStart, usesChar = 0, 0, false
	local lineStart, functionsOnLine = 1, 0
	for index, token in tokens do
		local value, previous = code(index), code(index - 1)

		if isName(index) then
			local name = value :: string
			if requires[name] and code(index + 1) == "(" and previous ~= "." and previous ~= ":" and previous ~= "function" then
				local range = script.values(index + 2, endOf(index + 1) - 1)[1]
				if range and isAssetNumber(range.first, range.last) then
					report("hidden-code", token.line)
				end
			elseif requires[name] and previous == "(" and code(index + 1) == "," then
				-- pcall(require, 123)
				local range = script.values(index + 2, #tokens)[1]
				if range and isAssetNumber(range.first, range.last) then
					report("hidden-code", token.line)
				end
			elseif name == "loadstring" or ((name == "getfenv" or name == "setfenv") and previous ~= ".") then
				report("hidden-code", token.line)
			elseif LOADERS[name] and previous == ":" and code(index + 1) == "(" then
				report("hidden-code", token.line)
			elseif name == "Clone" and previous == ":" and code(index - 2) == "script" and code(index - 3) ~= "." and not runsParallel then
				report("self-copy", token.line)
			elseif (name == "PostAsync" or name == "RequestAsync") and previous == ":" then
				report("sends-data", token.line)
			elseif name == "reverse" and code(index + 1) == "(" then
				local before = tokens[index - 2]
				local text = if previous == ":" and before and before.value == ")" then tokens[index - 3] elseif previous == "." then tokens[index + 2] else nil
				if text and text.kind == "string" then
					report("scrambled-code", token.line)
				end
			elseif name == "char" and previous == "." then
				usesChar = true
				if code(index + 1) == "(" then
					local count = 0
					for inner = index + 2, endOf(index + 1) do
						count += if tokens[inner].kind == "number" then 1 else 0
					end
					if count >= MANY_CODES then
						report("scrambled-code", token.line)
					end
				end
			end
			-- Tools that scramble code use names like IlIlIIl or _0x3fa2.
			if #name >= 6 and not lookalikes[name] and (string.find(name, "^[Il1]+$") or string.find(name, "^_0x%x+$")) then
				lookalikes[name] = true
				lookalikeCount += 1
				if lookalikeCount == 6 then
					report("scrambled-code", token.line)
				end
			end
		elseif token.kind == "string" and #token.value >= MANY_CODES * 2 then
			local _, decimal = string.gsub(token.value, "\\%d", "")
			local _, hex = string.gsub(token.value, "\\x", "")
			if decimal + hex >= MANY_CODES or (#token.value >= LONG_TEXT and string.find(token.value, "^[%w%+/=_%-\\]+$")) then
				report("scrambled-code", token.line)
			end
		end

		-- A long list of numbers from 0 to 255 is often hidden text.
		local number = if token.kind == "number" then tonumber(token.value) else nil
		if number and number <= 255 and number % 1 == 0 then
			run += 1
			runStart = if run == 1 then token.line else runStart
		elseif value ~= "," then
			run = 0
		end
		if run == MANY_CODES then
			lists["\0codes"] = true
			numbers["\0line" .. runStart] = true
		end

		-- A whole program squeezed onto one line.
		if index > 1 and tokens[index - 1].line ~= token.line then
			lineStart, functionsOnLine = index, 0
		end
		functionsOnLine += if value == "function" then 1 else 0
		if index - lineStart == 2500 and functionsOnLine >= 15 then
			report("scrambled-code", token.line)
		end

		-- Code pushed a long way to the right or down.
		local gap, position = 0, token.first - 1
		while position > 0 do
			local byte = string.byte(source, position)
			if byte ~= 32 and byte ~= 9 then
				break
			end
			gap += if byte == 9 then 4 else 1
			position -= 1
		end
		local before = tokens[index - 1]
		if gap >= LONG_GAP then
			report("off-screen-code", token.line)
		elseif before and token.line - before.line >= TALL_GAP and not string.find(string.sub(source, before.last + 1, token.first - 1), "%S") then
			report("off-screen-code", token.line)
		end
	end
	if usesChar and lists["\0codes"] then
		for name in numbers do
			local line = string.match(name, "^%zline(%d+)$")
			if line then
				report("scrambled-code", tonumber(line) :: number)
			end
		end
	end
end

return Hidden
end)()

local BugsModule = (function()
-- Finds serious bugs: lost progress, frozen games, and loops that pile up.

local Analysis = AnalysisModule
local Follow = FollowModule

local Bugs = {}

local STORE_MAKERS = { GetDataStore = true, GetOrderedDataStore = true, GetGlobalDataStore = true }
-- true means the call saves, false means it loads.
local STORE_CALLS = { GetAsync = false, GetSortedAsync = false, SetAsync = true, UpdateAsync = true, IncrementAsync = true, RemoveAsync = true }
local FRAME_EVENTS = Analysis.FRAME_EVENTS
local REPEATING_EVENTS = { CharacterAdded = true, PlayerAdded = true, Touched = true, CharacterAppearanceLoaded = true }

function Bugs.check(script, source: string, context, report: (string, number, any?, any?, any?) -> (), insertAfter: (number, string) -> any)
	local tokens, code, isName, endOf = script.tokens, script.code, script.isName, script.endOf
	local chainStart, startsStatement = script.chainStart, script.startsStatement
	local file = script.file
	local function enclosing(index: number): any
		local best = nil
		for _, func in script.functions do
			if index >= func.first and index <= func.last and (not best or func.first > best.first) then
				best = func
			end
		end
		return best
	end

	-- Saving and loading -----------------------------------------------------------------------

	local stores: { [string]: boolean } = {}
	for index = 1, #tokens do
		if code(index) == "=" and isName(index - 1) then
			local range = script.values(index + 1, #tokens)[1]
			for inner = if range then range.first else 1, if range then range.last else 0 do
				if script.functionAt[inner] then
					break
				elseif STORE_MAKERS[code(inner) or ""] then
					stores[code(index - 1) :: string] = true
				end
			end
		end
	end
	local function isGuarded(index: number): boolean
		for _, func in script.functions do
			if index >= func.first and index <= func.last then
				if script.guarded[func] or (context and Follow.isProtected(func.record, context)) then
					return true
				end
			end
		end
		return false
	end
	-- A save that stands alone can be wrapped. If its result is used, the owner must decide what to do.
	local function saveFix(index: number): any
		local first, last = chainStart(index - 2), endOf(index + 1)
		local after = tokens[last + 1]
		if not startsStatement(first) or (after and after.kind == "symbol" and after.value ~= ";" and after.value ~= "(" and after.value ~= ")") then
			return nil
		end
		for inner = first, last do
			if code(inner) == "..." then
				return nil
			end
		end
		local text = string.sub(source, tokens[first].first, tokens[last].last)
		return { {
			first = tokens[first].first, last = tokens[last].last, line = tokens[first].line, old = text,
			text = `do local saved, problem = pcall(function() {text} end) if not saved then warn("Saving failed: " .. tostring(problem)) end end`,
		} }
	end
	-- "local ok, data = pcall(...)" where ok is never looked at again.
	local function loadErrorIgnored(index: number)
		for back = index, 1, -1 do
			if (code(back) == "pcall" or code(back) == "xpcall") and code(back + 1) == "(" then
				if endOf(back + 1) < index then
					return
				end
				if code(back - 1) == "=" and isName(back - 2) and code(back - 3) == "," and isName(back - 4) then
					local ok, scope = code(back - 4), enclosing(back)
					for inner = endOf(back + 1), if scope then scope.last else #tokens do
						if code(inner) == ok then
							return
						end
					end
					report("ignored-load-error", tokens[back].line)
				end
				return
			end
		end
	end

	local savesAt, leaves, closes = nil, context ~= nil and context.leaves, context ~= nil and context.closes
	for index = 1, #tokens do
		leaves = leaves or code(index) == "PlayerRemoving"
		closes = closes or code(index) == "BindToClose"
		local writes = if code(index - 1) == ":" or code(index - 1) == "." then STORE_CALLS[code(index) or ""] else nil
		if writes ~= nil then
			local isStore = isName(index - 2) and stores[code(index - 2) :: string]
			local open = if code(index - 2) == ")" then script.opens[index - 2] else nil
			isStore = isStore or (open ~= nil and STORE_MAKERS[code(open - 1) or ""])
			if code(index - 2) == "]" and script.opens[index - 2] then
				isStore = stores[code(script.opens[index - 2] - 1) or ""] -- stores[name]:GetAsync(key)
			end
			if isStore then
				if writes then
					savesAt = savesAt or index
				else
					loadErrorIgnored(index)
				end
				if code(index - 1) == ":" and code(index + 1) == "(" and not isGuarded(index) then
					report("unprotected-save", tokens[index].line, nil, if writes and isName(index - 2) then saveFix(index) else nil)
				end
			end
		end
	end
	-- "local _, data = Retry.run(Stores.read, ...)": the first result says whether loading worked.
	script.eachGiven(function(index: number, range, _, func)
		local first = chainStart(index)
		if code(first - 1) ~= "=" or not isName(first - 2) or code(first - 3) ~= "," or not isName(first - 4) or code(first - 5) ~= "local" then
			return
		end
		local call = script.callAt(index)
		local catches = call.name == "pcall" or call.name == "xpcall" or Follow.callHas(call, "guards", file, context, true)
		if not catches or not (if func then Follow.has(func.record, "loads", context, true) else Follow.callHas(script.callAt(range.last), "loads", file, context, true)) then
			return
		end
		local ok, scope = code(first - 4), enclosing(index)
		for inner = endOf(index + 1), if scope then scope.last else #tokens do
			if code(inner) == ok and ok ~= "_" then
				return
			end
		end
		report("ignored-load-error", tokens[index].line)
	end)
	-- "Store.write(...)" without protection, while others call it through pcall because it can fail.
	for index = 1, if context then #tokens else 0 do
		if isName(index) and code(index + 1) == "(" and code(index - 1) ~= "function" then
			local records, exact = Follow.candidates(script.callAt(index), file, context)
			local raw = if exact and #records == 1 then records[1] else nil
			if raw and raw.rawLine and not isGuarded(index) and Follow.isProtected(raw, context) then
				report("unprotected-save", tokens[index].line, nil, nil, { { file = file, line = tokens[index].line }, { file = raw.file, line = raw.rawLine } })
			end
		end
	end
	if savesAt and leaves and not closes then
		report("no-shutdown-save", tokens[savesAt].line)
	end

	-- Loops --------------------------------------------------------------------------------------

	local function neverPauses(start: number): boolean
		local index, last = start + 1, endOf(start)
		while index < last do
			local value, func = code(index), script.functionAt[index]
			if func and not script.runsInPlace(func) then
				index = func.last
			elseif value == "]" and code(index + 1) == "(" then
				return false -- states[state]() may wait for as long as it wants.
			elseif not func and isName(index) then
				if value == "break" or value == "return" or value == "error" or script.isPause(index) then
					return false
				end
				if code(index + 1) == "(" and script.assigned[value :: string] and not script.functionNamed[value :: string] and code(index - 1) ~= "." and code(index - 1) ~= ":" then
					return false -- A function kept in a variable.
				elseif code(index + 1) == "(" or script.functionNamed[value :: string] then
					local call = script.callAt(index)
					if Follow.callHas(call, "waits", script.file, context) then
						return false
					end
					-- We can't see inside a required module that wasn't read, so don't guess.
					local receiver = if code(index - 1) == "." or code(index - 1) == ":" then code(index - 2) else value
					local known = context and context.byName[value :: string]
					if script.aliases[receiver or ""] and not known then
						return false
					end
				end
			end
			index += 1
		end
		return true
	end
	for index = 1, #tokens do
		local value = code(index)
		if value == "while" and (code(index + 1) == "true" or (tokens[index + 1] and tokens[index + 1].kind == "number")) and code(index + 2) == "do" then
			if neverPauses(index + 2) then
				report("freezing-loop", tokens[index].line, nil, { insertAfter(index + 2, " task.wait()") })
			end
		elseif value == "repeat" and isName(index) and code(index - 1) ~= "." then
			local last = endOf(index)
			if code(last) == "until" and (code(last + 1) == "false" or code(last + 1) == "nil") and code(last + 2) ~= "or" and neverPauses(index) then
				report("freezing-loop", tokens[index].line, nil, { insertAfter(index, " task.wait()") })
			end
		elseif FRAME_EVENTS[value or ""] and code(index - 1) == "." and code(index + 1) == ":" and code(index + 2) == "Connect" and startsStatement(chainStart(index)) then
			-- Nobody keeps this connection, so it can never be stopped.
			for _, func in script.functions do
				if index >= func.first and index <= func.last then
					local starts = REPEATING_EVENTS[code(func.start - 4) or ""] and code(func.start - 1) == "("
					for at = 1, if func.name and not starts then #tokens else 0 do
						starts = starts or (code(at) == func.name and code(at - 1) == "(" and code(at + 1) == ")" and REPEATING_EVENTS[code(at - 4) or ""])
					end
					if starts then
						report("stacking-loop", tokens[index].line)
					end
				end
			end
		elseif REPEATING_EVENTS[value or ""] and code(index - 1) == "." and code(index + 1) == ":" and code(index + 3) == "(" and (code(index + 2) == "Connect" or code(index + 2) == "connect") then
			-- The loop may start in a function that this event calls, here or in another script.
			local given = index + 4
			local func = script.functionAt[given] or script.functionNamed[code(given) or ""]
			local ways = {}
			if func then
				for _, call in func.record.calls do
					table.insert(ways, call)
				end
			elseif isName(given) and code(given + 1) == "." and isName(given + 2) and code(given + 3) == ")" then
				local call = table.clone(script.callAt(given + 2))
				call.colon = false
				table.insert(ways, call)
			end
			for _, call in ways do
				local records, exact = Follow.candidates(call, file, context)
				local way = if exact and #records == 1 then Follow.wayTo(records[1], "stackLine", context) else nil
				if way and (#way > 1 or way[1].file ~= file and way[1].file.module ~= file.module) then
					table.insert(way, 1, { file = file, line = call.line })
					report("stacking-loop", call.line, nil, nil, way)
				elseif way and #way == 1 and func then
					report("stacking-loop", way[1].line)
				end
			end
		end
	end

	-- Client and server mix-ups ---------------------------------------------------------------------

	local localPlayers, localStats = { LocalPlayer = true }, {}
	local function mentions(first: number, last: number, names: { [string]: boolean }): boolean
		for index = first, last do
			if names[code(index) or ""] then
				return true
			end
		end
		return false
	end
	local LEADERSTATS = { leaderstats = true }
	-- Is this the player's own stat, as seen on their device: stats.Coins
	local function isLocalStat(first: number, last: number): boolean
		return code(last) ~= "Value" and last > first and (localStats[code(first) or ""] == true or (mentions(first, last, localPlayers) and mentions(first, last, LEADERSTATS)))
	end
	for index, token in tokens do
		local value = code(index)
		if value == "=" or value == "+=" or value == "-=" then
			local range = script.values(index + 1, #tokens)[1]
			if value == "=" and isName(index - 1) and code(index - 2) ~= "." and range then
				local name = code(index - 1) :: string
				if code(range.last) == "LocalPlayer" then
					localPlayers[name] = true
				elseif range.last - range.first < 16 and mentions(range.first, range.last, localPlayers) then
					local isStats = false
					for inner = range.first, range.last do
						isStats = isStats or tokens[inner].value == "leaderstats"
					end
					localStats[name] = if isStats and code(range.last) ~= "Value" then true else nil
				end
			elseif code(index - 1) == "Value" and code(index - 2) == "." then
				local first = chainStart(index - 1)
				if localStats[code(first) or ""] or (mentions(first, index, localPlayers) and mentions(first, index, LEADERSTATS)) then
					report("client-stats", token.line)
				end
			end
		elseif value == "(" and script.mentions.LocalPlayer and isName(index - 1) and code(index - 2) ~= "function" and code(index + 1) ~= ")" then
			for argument, range in script.values(index + 1, endOf(index) - 1) do
				if range.last - range.first < 8 and isLocalStat(range.first, range.last) then
					local call = script.callAt(index - 1)
					local need, trail = Follow.reaches(call, argument, "value", file, context)
					if need and trail then
						table.insert(trail, 1, { file = file, line = token.line })
						report("client-stats", token.line, nil, nil, trail)
					end
				end
			end
		elseif value == "InvokeClient" and code(index - 1) == ":" and code(index + 1) == "(" then
			report("invoke-client", token.line)
		elseif value == "PromptProductPurchaseFinished" and code(index + 1) == ":" and code(index + 3) == "(" then
			local func = script.functionAt[index + 4] or script.functionNamed[code(index + 4) or ""]
			for inner = if func then func.first else 1, if func then func.last else 0 do
				if isName(inner) and (Analysis.isMoney(code(inner) :: string) or code(inner) == "Clone") then
					report("wrong-receipt", token.line)
					break
				end
			end
		end
	end
end

return Bugs
end)()

local LinksModule = (function()
-- Finds mistakes between scripts: calling a function that isn't there, modules stuck waiting for each
-- other, and remotes that nobody listens to. It stays quiet whenever a module is too clever to be sure.

local Analysis = AnalysisModule
local Follow = FollowModule

local Links = {}

-- Second values that may really be another player, so sending a player is fine.
local MAYBE_PLAYER = { "player", "plr", "target", "other", "victim", "who", "from", "to", "friend", "user", "opponent", "partner" }

-- The names inside "{ start = f, stop = g }".
local function keysOf(script, open: number, defs)
	local index, last = open + 1, script.endOf(open)
	while index < last do
		if script.code(index + 1) == "=" and script.isName(index) then
			local func = script.functionAt[index + 2]
			defs[script.code(index)] = if func then { method = false, params = func.params } else {}
		end
		local ranges = script.values(if script.code(index + 1) == "=" then index + 2 else index, last - 1)
		index = if ranges[1] then math.max(ranges[1].last + 1, index + 1) else index + 1
		if script.code(index) == "," or script.code(index) == ";" then
			index += 1
		end
	end
end

-- What a module gives to the scripts that require it. `open` means we can't be sure of the whole list.
local function describe(script)
	local tokens, code, isName = script.tokens, script.code, script.isName
	local info = { count = 1, open = true, defs = {}, loads = script.loads, file = script.file }
	local at = script.returnAt
	if not at then
		return info
	end
	if code(at + 1) == "{" and script.endOf(at + 1) >= #tokens - 1 then
		info.open = false
		keysOf(script, at + 1, info.defs)
		return info
	end
	local name = code(at + 1)
	if not isName(at + 1) or at + 1 < #tokens and code(at + 2) ~= ";" then
		return info
	end
	info.open = false
	local made = 0
	for index = 1, #tokens do
		if code(index) == name and code(index - 1) ~= "." and code(index - 1) ~= ":" then
			local after = code(index + 1)
			if after == "=" then
				made += 1
				if code(index + 2) == "{" and script.values(index + 2, #tokens)[1].last == script.endOf(index + 2) then
					keysOf(script, index + 2, info.defs)
				else
					info.open = true
				end
			elseif after == "[" then
				local close = script.endOf(index + 1)
				if code(close + 1) == "=" then
					if tokens[index + 2] and tokens[index + 2].kind == "string" and close == index + 3 then
						info.defs[tokens[index + 2].value] = {}
					else
						info.open = true
					end
				end
			elseif (after == "." or after == ":") and code(index - 1) == "function" then
				local func = script.functionAt[index - 1]
				if func and (code(index + 3) == "(" or code(index + 3) == "<") then
					info.defs[code(index + 2)] = { method = func.method, params = func.params }
				end
			elseif after == "." and code(index + 3) == "=" then
				local func = script.functionAt[index + 4]
				info.defs[code(index + 2)] = if func then { method = false, params = func.params } else {}
			elseif (code(index - 1) == "(" or code(index - 1) == ",") and (after == ")" or after == ",") then
				-- Another function gets the whole module and may add to it. "setmetatable(object, Class)" doesn't.
				local isClass = code(index - 1) == "," and after == ")"
				local open = index - 1
				while open > 0 and code(open) ~= "(" do
					open = if script.opens[open] then script.opens[open] - 1 else open - 1
				end
				if not (isClass and code(open - 1) == "setmetatable") then
					info.open = true
				end
			end
		end
	end
	info.open = info.open or made ~= 1
	return info
end

local function firesAt(script, index: number): string?
	local value = script.code(index)
	return if (value == "FireServer" or value == "InvokeServer") and script.code(index - 1) == ":" then script.nameEnding(index - 2) else nil
end

function Links.collect(script, context, module: string?)
	local links = context.links
	local tokens, code, isName = script.tokens, script.code, script.isName
	if module then
		local known = links.modules[module]
		if known then
			known.count += 1
		else
			links.modules[module] = describe(script)
		end
	end
	local fired, mentioned = {}, {}
	-- A script that only makes the remotes knows all their names, but doesn't listen to them.
	local onlyMakes = false
	for _, token in tokens do
		onlyMakes = onlyMakes or (token.kind == "string" and (token.value == "RemoteEvent" or token.value == "RemoteFunction" or token.value == "UnreliableRemoteEvent"))
	end
	onlyMakes = onlyMakes and not script.file.hearsPlayers and script.mentions.Instance == true
	for index = 1, #tokens do
		local token, value = tokens[index], code(index)
		if token.kind ~= "symbol" and #token.value > 2 and not (onlyMakes and token.kind == "string") then
			mentioned[token.value] = true
		end
		local name = firesAt(script, index)
		if name then
			fired[name] = true
		elseif (value == "OnServerEvent" or value == "OnServerInvoke") and code(index - 1) == "." then
			local remote = script.nameEnding(index - 2)
			-- for name, handler in handlers do folder[name].OnServerEvent:Connect(handler) end
			local open = script.opens[index - 2]
			local holder = if open and isName(open + 1) and script.endOf(open) == open + 2 then script.loopTable[code(open + 1) :: string] else nil
			local all = 0
			for _, func in if holder then script.functions else {} do
				if func.owner == holder and func.name then
					links.heard[func.name] = { params = func.params, call = nil, file = script.file }
					all += 1
				end
			end
			for _, at in if holder then script.refs[holder] or {} else {} do
				if code(at - 3) == "=" and isName(at - 4) then
					links.heard[code(at - 4)] = { params = {}, call = script.callAt(at), file = script.file }
					all += 1
				end
			end
			if all > 0 then
				continue
			end
			local isBare = isName(index - 2) and code(index - 3) ~= "." and code(index - 3) ~= ":"
			if not remote or (isBare and not script.paths[code(index - 2) :: string]) then
				links.hearsAny = true -- Someone listens to remotes we can't name, so don't guess.
			else
				local at = if code(index + 1) == ":" then index + 4 else index + 2
				local func = script.functionAt[at] or script.functionNamed[code(at) or ""]
				local isElsewhere = not func and isName(at) and code(at + 1) == "." and isName(at + 2) and code(at + 3) ~= "("
				links.heard[remote] = { params = if func then func.params else {}, call = if isElsewhere then script.callAt(at + 2) else nil, file = script.file }
			end
		elseif script.aliases[value or ""] and code(index + 1) == "." and (code(index + 3) == "=" or code(index - 1) == "function") then
			local patched = script.aliases[value :: string]
			links.patched[patched] = links.patched[patched] or {}
			links.patched[patched][code(index + 2)] = true
		end
	end
	for name in mentioned do
		if not fired[name] then
			links.mentioned[name] = true
		end
	end
end

-- How many letters differ, to suggest the name that was probably meant.
local function difference(a: string, b: string): number
	local row = {}
	row[0] = 0
	for j = 1, #b do
		row[j] = j
	end
	for i = 1, #a do
		local corner = row[0]
		row[0] = i
		for j = 1, #b do
			local cost = if string.byte(a, i) == string.byte(b, j) then 0 else 1
			corner, row[j] = row[j], math.min(row[j] + 1, row[j - 1] + 1, corner + cost)
		end
	end
	return row[#b]
end
local function closest(name: string, defs: { [string]: any }): string?
	local best: string?, bestScore = nil, math.max(3, #name // 2) + 1
	for other in defs do
		local score = difference(string.lower(name), string.lower(other))
		if score < bestScore or (score == bestScore and other < (best or "")) then
			best, bestScore = other, score
		end
	end
	return best
end

-- The shortest circle of modules that starts and ends at this one.
local function circle(start: string, modules): { string }?
	local cameFrom: { [string]: string } = {}
	local queue, position = { start }, 1
	while queue[position] and position < 5000 do
		local current = queue[position]
		position += 1
		for name in modules[current].loads do
			if name == start then
				local path = { start }
				local at: string? = current
				while at do
					table.insert(path, 1, at)
					at = if at == start then nil else cameFrom[at]
				end
				return path
			end
			if modules[name] and modules[name].count == 1 and not cameFrom[name] then
				cameFrom[name] = current
				table.insert(queue, name)
			end
		end
	end
	return nil
end

function Links.check(script, context, module: string?, report)
	local links = context.links
	local tokens, code, isName = script.tokens, script.code, script.isName

	local own = if module then links.modules[module] else nil
	if module and own and own.count == 1 then
		local path = circle(module, links.modules)
		local isFirst = path ~= nil
		for _, name in path or {} do
			isFirst = isFirst and module <= name -- Report each circle once.
		end
		if path and isFirst then
			local trail = {}
			for index, name in path do
				local nextName = path[index + 1]
				local info = links.modules[name]
				table.insert(trail, { file = info.file, line = info.loads[nextName or path[2]] })
			end
			report("load-loop", trail[1].line, nil, nil, trail)
		end
	end

	for index = 1, #tokens do
		local name = code(index)
		local module_ = if isName(index) then script.aliases[name :: string] else nil
		local separator = code(index + 1)
		if module_ and (separator == "." or separator == ":") and code(index - 1) ~= "." and code(index - 1) ~= ":" and code(index - 1) ~= "function" and isName(index + 2) and code(index + 3) == "(" then
			local info = links.modules[module_]
			local called = code(index + 2) :: string
			local def = if info then info.defs[called] else nil
			if info and info.count == 1 and not info.open and not def and not (links.patched[module_] and links.patched[module_][called]) then
				local meant = closest(called, info.defs)
				report("missing-function", tokens[index].line, {
					why = `{module_} has no function called "{called}", so this line stops the script with an error.`,
					todo = if meant then `Did you mean "{meant}"? If not, add "{called}" to {module_}.` else nil,
				})
			elseif info and info.count == 1 and def and def.params then
				local given = script.values(index + 4, script.endOf(index + 3) - 1)
				local first = given[1]
				local isRest = #given > 0 and code(given[#given].last) == "..."
				local shifted = false
				if def.method and separator == "." then
					local passesObject = first and first.first == first.last and (code(first.first) == name or code(first.first) == "self" or string.lower(tokens[first.first].value) == string.lower(module_))
					shifted = #def.params > 0 and #given <= #def.params and not passesObject
				elseif not def.method and separator == ":" then
					local owner = string.lower(def.params[1] or "self")
					shifted = owner ~= "self" and owner ~= "_" and owner ~= "class" and owner ~= "this" and def.params[1] ~= "..." and #given >= #def.params
				end
				if shifted and not isRest then
					local right = if separator == "." then ":" else "."
					local token = tokens[index + 1]
					report("wrong-call", tokens[index].line, {
						todo = `Write {name}{right}{called}(...) instead of {name}{separator}{called}(...).`,
					}, { { first = token.first, last = token.last, text = right, line = token.line, old = separator } })
				end
			end
		end

		-- "profile.Release()" where the only functions called Release belong to objects: function Profile:Release()
		if separator == "." and isName(index) and code(index - 1) ~= "." and code(index - 1) ~= ":" and isName(index + 2) and code(index + 3) == "(" and code(index - 1) ~= "function" and not module_ then
			local records = context.byName[code(index + 2)] or {}
			local isClass, params = false, 0
			for _, record in records do
				isClass = isClass or string.lower(record.owner or "") == string.lower(name :: string)
				params = math.max(params, #record.params)
			end
			for _, record in records do
				isClass = isClass and record.method and record.owner ~= name
			end
			local given = script.values(index + 4, script.endOf(index + 3) - 1)
			local first = given[1]
			if isClass and #given <= params and not (first and (code(first.last) == name or code(given[#given].last) == "...")) then
				local token = tokens[index + 1]
				report("wrong-call", tokens[index].line, {
					todo = `Write {name}:{code(index + 2)}(...) instead of {name}.{code(index + 2)}(...).`,
				}, { { first = token.first, last = token.last, text = ":", line = token.line, old = "." } })
			end
		end
		-- "self.wallet.Add(5)" where Wallet:Add needs the object before the dot.
		local like = if separator == "." and isName(index) and code(index - 1) == "." and isName(index + 2) and code(index + 3) == "(" then context.lowerNames[string.lower(name :: string)] else nil
		local class = if like then links.modules[like] else nil
		local method = if class and class.count == 1 and like ~= module then class.defs[code(index + 2)] else nil
		if method and method.method then
			local given = script.values(index + 4, script.endOf(index + 3) - 1)
			local first = given[1]
			local passesObject = first and (code(first.last) == name or code(first.first) == "self" and first.first == first.last)
			if #given <= #method.params and not passesObject and not (first and code(given[#given].last) == "...") then
				local token = tokens[index + 1]
				report("wrong-call", tokens[index].line, {
					todo = `Write {name}:{code(index + 2)}(...) instead of {name}.{code(index + 2)}(...).`,
				}, { { first = token.first, last = token.last, text = ":", line = token.line, old = "." } })
			end
		end

		local remote = firesAt(script, index)
		if remote then
			local isBare = isName(index - 2) and code(index - 3) ~= "." and code(index - 3) ~= ":"
			local isKnown = not isBare or script.paths[code(index - 2) :: string] ~= nil
			local listener = links.heard[remote]
			local params = if listener then listener.params else nil
			if listener and listener.call then
				local records, exact = Follow.candidates(listener.call, listener.file, context)
				params = if exact and #records == 1 then records[1].params else params
			end
			if isKnown and not params and not links.hearsAny and not links.mentioned[remote] then
				report("unheard-remote", tokens[index].line)
			elseif params and params[2] and params[1] ~= "..." and params[2] ~= "..." and not Analysis.hasWord(params[2], MAYBE_PLAYER) then
				local first = script.values(index + 2, script.endOf(index + 1) - 1)[1]
				local range = if first and first.first == first.last then script.assigned[code(first.first) or ""] else nil
				if first and (code(first.last) == "LocalPlayer" or (range and code(range.last) == "LocalPlayer")) then
					report("player-sent-twice", tokens[index].line, { todo = `Leave the player out: start with "{params[2]}", because Roblox adds the player for you.` })
				end
			end
		end
	end
end

return Links
end)()

local CheckerModule = (function()
-- The checks. Uses no Roblox features, so everything here can be tested outside Studio.

local Rules = RulesModule
local Analysis = AnalysisModule
local Follow = FollowModule
local Hidden = HiddenModule
local Bugs = BugsModule
local Links = LinksModule

local Checker = {}

type Edit = { first: number, last: number, text: string, line: number, old: string }
type Step = { where: string, line: number, code: string, source: string, target: any }
type Finding = {
	rule: string,
	label: string,
	title: string,
	why: string,
	todo: string,
	line: number?,
	where: string?,
	-- The line of code itself, shortened.
	code: string?,
	-- The way the problem travels, when it goes through more than one place.
	path: { Step }?,
	module: string?,
	-- Only set when the plugin can fix it. `source` is the exact script the edits were made for.
	edits: { Edit }?,
	source: string?,
}
type Place = { chatVersion: string, adminTools: { string }, textBoxes: { string }, oddNames: { string }?, unread: { string }? }

local MESSAGE_HOOKS = { "OnIncomingMessage", "MessageReceived", "SendingMessage", "ShouldDeliverCallback", "OnBubbleAdded", "OnChatWindowAdded" }
local ADMIN_TOOLS = { "adonis", "kohl's admin", "kohls admin", "hd admin", "hdadmin" }
local VIRUS_NAMES = { "vaccine", "anti-lag", "anti lag", "antilag", "infected", "infection", "virus", "4d being", "spread", "wildfire" }
local JOINT_SEARCHES = { IsA = true, FindFirstChildOfClass = true, FindFirstChildWhichIsA = true }
local AVATAR_JOINTS = { Neck = true, Waist = true, RightShoulder = true, LeftShoulder = true, RightHip = true, LeftHip = true }
local PLAYER_NAMES = Analysis.PLAYER_NAMES
local LISTENS = { on = true, connect = true, listen = true, bind = true, handle = true, once = true, onevent = true, oninvoke = true, setcallback = true, bindevents = true, bindfunctions = true, onserver = true, onserverevent = true, onserverinvoke = true }

local LIMIT_HELPER = [[
-- Added by Chat Rule Checker: allows one text change per minute for each player.
local ChatRules_lastChange = {}
local function ChatRules_tooSoon(player, key)
	local id = player.UserId .. ":" .. key
	local now = os.clock()
	if ChatRules_lastChange[id] and now - ChatRules_lastChange[id] < 60 then
		return true
	end
	ChatRules_lastChange[id] = now
	return false
end
]]
local FILTER_HELPER = [[
-- Added by Chat Rule Checker: returns the filtered text, or nil if it can't be shown.
local function ChatRules_filter(player, text, key): any
	if typeof(text) ~= "string" or ChatRules_tooSoon(player, key) then
		return nil
	end
	local ok, filtered = pcall(function()
		local result = game:GetService("TextService"):FilterStringAsync(text, player.UserId)
		return result:GetNonChatStringForBroadcastAsync()
	end)
	return if ok then filtered else nil
end
]]

Checker.LABELS = {}
for _, label in Rules.labels do
	table.insert(Checker.LABELS, label.name)
end
Checker.newContext = Analysis.newContext

-- Learns one script. Do this for every script in the game before checking any of them.
-- `module` is the script's name, `where` its full place in the game, and `target` the script itself.
-- Returns what to give to Checker.forget when the script changes.
function Checker.collect(source: string, context: any, module: string?, where: string?, target: any): any
	local script = Analysis.collect(source, context, module, where, target)
	Links.collect(script, context, module)
	return script.file
end
Checker.forget = Follow.forget

-- Which problem each kind of harm is. "text" and "amount" follow a value, the others an object the player picked.
local RULE_FOR = { text = "unfiltered-text", amount = "client-amount", hit = "client-hit", item = "free-item", kick = "client-kick", delete = "client-delete" }
local PICKS = { "hit", "item", "kick", "delete" }

local function short(line: string?): string
	local text = string.match(line or "", "^%s*(.-)%s*$") :: string
	if #text <= 90 then
		return text
	end
	local last = 90
	while last > 0 and bit32.band(string.byte(text, last + 1), 0xC0) == 0x80 do
		last -= 1 -- Don't cut a letter such as "é" in half.
	end
	return string.sub(text, 1, last) .. "..."
end

local function make(rule: string, line: number?, where: string?, words: { why: string?, todo: string? }?): Finding
	local text = Rules.text[rule]
	return {
		rule = rule, label = text.label, title = text.title, line = line, where = where,
		why = if words and words.why then words.why else text.why,
		todo = if words and words.todo then words.todo else text.todo,
	}
end

function Checker.isAdminTool(name: string): boolean
	return Analysis.hasWord(name, ADMIN_TOOLS)
end

function Checker.isSuspiciousName(name: string): boolean
	return not string.find(name, "%S") or table.find(VIRUS_NAMES, string.lower(name)) ~= nil
end

function Checker.checkPlace(place: Place): { Finding }
	local findings = {}
	if place.chatVersion == "LegacyChatService" then
		table.insert(findings, make("old-chat-system", nil, "TextChatService"))
	end
	local lists: { { rule: string, paths: { string }? } } = {
		{ rule = "odd-name", paths = place.oddNames },
		{ rule = "admin-tool", paths = place.adminTools },
		{ rule = "unread-script", paths = place.unread },
		{ rule = "text-box", paths = place.textBoxes },
	}
	for _, list in lists do
		for _, path in list.paths or {} do
			table.insert(findings, make(list.rule, nil, path))
		end
	end
	return findings
end

function Checker.checkScript(source: string, context: any?, module: string?, where: string?, target: any): { Finding }
	local script = Analysis.analyze(source, module, where, target)
	Analysis.recordFlows(script, context)
	script.findGuards(context)
	local file = script.file
	local tokens, code, isName, endOf = script.tokens, script.code, script.isName, script.endOf
	local findings: { Finding } = {}
	local seen = {}
	local lines = string.split(source, "\n")

	local function report(rule: string, line: number, words: { why: string?, todo: string? }?, edits: { Edit }?, trail: { any }?)
		local key = rule .. ":" .. line
		if seen[key] then
			return
		end
		seen[key] = true
		local finding = make(rule, line, nil, words)
		finding.code, finding.module = short(lines[line]), module
		if edits then
			finding.edits, finding.source = edits, source
		end
		if trail and #trail > 1 then
			local path: { Step } = {}
			for _, step in trail do
				local from = step.file
				from.lines = from.lines or string.split(from.source, "\n")
				local place = from.where or from.module or "this script"
				local before = path[#path]
				if not before or before.where ~= place or before.line ~= step.line then
					table.insert(path, { where = place, line = step.line, code = short((from.lines :: any)[step.line]), source = from.source, target = from.target })
				end
			end
			finding.path = if #path > 1 then path else nil
		end
		table.insert(findings, finding)
	end
	-- The way from a line in this script to where the harm happens.
	local function from(index: number, trail: { any }?): { any }
		local steps = { { file = file, line = tokens[index].line } }
		table.move(trail or {}, 1, #(trail or {}), 2, steps)
		return steps
	end

	-- Building fixes ------------------------------------------------------------------------

	local function insertAfter(index: number, text: string): Edit
		return { first = tokens[index].last + 1, last = tokens[index].last, text = text, line = tokens[index].line, old = "" }
	end
	local function helperEdits(needsFilter: boolean): { Edit }
		local limit = script.functionNamed["ChatRules_tooSoon"]
		if limit then
			if needsFilter and not script.functionNamed["ChatRules_filter"] then
				return { insertAfter(limit.last, "\n" .. string.gsub(FILTER_HELPER, "\n$", "")) }
			end
			return {}
		end
		-- "--!strict" and similar lines only work at the very top, so go below them.
		local position, line = 1, 1
		while string.sub(source, position, position + 2) == "--!" do
			local newline = string.find(source, "\n", position, true)
			if not newline then
				break
			end
			position, line = newline + 1, line + 1
		end
		local text = LIMIT_HELPER .. (if needsFilter then FILTER_HELPER else "") .. "\n"
		return { { first = position, last = position - 1, text = text, line = line, old = "" } }
	end
	-- Puts a statement at the start of a function, matching how its code is laid out.
	local function startOf(func, statements: { string }): Edit?
		local bracket, nextToken = func.first - 1, tokens[func.first]
		if code(bracket) ~= ")" or not nextToken or code(func.first) == ":" then
			return nil -- A return type sits here, so the right place isn't certain.
		end
		if nextToken.line == tokens[bracket].line then
			return insertAfter(bracket, " " .. table.concat(statements, " "))
		end
		local indent = string.match(string.sub(source, 1, nextToken.first - 1), "([ \t]*)$") or ""
		if code(func.first) == "end" then
			indent ..= "\t"
		end
		return insertAfter(bracket, "\n" .. indent .. table.concat(statements, "\n" .. indent))
	end
	local function withHelpers(edit: Edit?, needsFilter: boolean): { Edit }?
		if not edit then
			return nil
		end
		local edits = helperEdits(needsFilter)
		table.insert(edits, edit)
		return edits
	end

	-- Player input ----------------------------------------------------------------------------

	-- Every token a function runs, including functions it calls in this script.
	local function namesUsed(func): { [string]: boolean }
		local used, visited, queue = {}, { [func] = true }, { func }
		while #queue > 0 do
			local current = table.remove(queue) :: any
			for index = current.first, current.last do
				if isName(index) then
					local name = code(index) :: string
					used[name] = true
					local called = script.functionNamed[name]
					if called and not visited[called] then
						visited[called] = true
						table.insert(queue, called)
					end
				end
			end
		end
		return used
	end

	-- The handler is in another script: ask what it does with each thing the player sends.
	local function checkElsewhere(index: number, call: any)
		for argument = 2, 8 do
			for kind, rule in RULE_FOR do
				local need, trail = Follow.reaches(call, argument, kind, file, context)
				if need then
					report(rule, tokens[index].line, if kind == "amount" then { why = Rules.amountWhy[need] } else nil, nil, from(index, trail))
				end
			end
		end
	end
	local function referenceTo(index: number): any
		local original: any = script.callAt(index)
		local call = table.clone(original)
		call.colon = false
		return call
	end

	local handled = {}
	-- `skip` is how many parameters come from Roblox instead of the player's device.
	-- `limited` means the code that calls this handler already limits how often players can do it.
	-- `isAdmin` means that code only runs it for admins, so only the chat rules matter.
	-- `isChecked` means that code checks the numbers first.
	local function checkHandler(func, skip: number?, limited: boolean?, isAdmin: boolean?, isChecked: boolean?)
		if handled[func] then
			return
		end
		handled[func] = true
		local trusted = skip or 1
		local found = script.trace(func, trusted, context)
		local shows = {}
		for _, sink in found.shows do
			if next(sink.known.params) and sink.known.given and not sink.maybe then
				table.insert(shows, { index = sink.index, known = sink.known, trail = if sink.known.leak then { sink.known.leak } else nil })
			end
		end
		for _, pass in found.passes do
			if pass.known.given and next(pass.known.params) then
				local need, trail = Follow.reaches(pass.call, pass.argument, "text", file, context, { certain = pass.known.given == "text", cleaned = pass.known.cleaned })
				if need then
					table.insert(shows, { index = pass.index, known = pass.known, trail = trail })
				end
			end
			if pass.known.counts and next(pass.known.params) then
				local need, trail = Follow.reaches(pass.call, pass.argument, "amount", file, context)
				local open = (pass.checks :: any).open
				if need and pass.checks[need] and open then
					local seen = { only = open, matched = false }
					need, trail = Follow.reaches(pass.call, pass.argument, "amount", file, context, seen)
					need = if seen.matched and need == "limit" then need else nil
				elseif need and pass.checks[need] then
					need = nil
				end
				if need and not isAdmin and not isChecked then
					report("client-amount", tokens[pass.index].line, { why = Rules.amountWhy[need] }, nil, from(pass.index, trail))
				end
			end
		end
		for _, store in found.stores do
			for _, kind in { "text", "amount" } do
				if kind == "text" and store.known.text == "text" or kind == "amount" and store.known.counts then
					local need, trail = Follow.fromStore({ key = store.key, param = 0, kind = kind, line = 0, checks = store.checks }, kind, file, context)
					if need and kind == "text" then
						table.insert(shows, { index = store.index, known = store.known, trail = trail })
					elseif need and not isAdmin and not isChecked then
						report("client-amount", tokens[store.index].line, { why = Rules.amountWhy[need] }, nil, from(store.index, trail))
					end
				end
			end
		end
		for _, item in found.keeps do
			for _, kind in if isAdmin then {} else { "kick", "delete", "item", "hit" } do
				local need, trail = Follow.fromStore({ key = item.key, param = 0, kind = "pick", line = 0, checks = item.checks }, kind, file, context)
				if need and not Follow.proves(func.record, kind, context) then
					report(RULE_FOR[kind], tokens[item.index].line, nil, nil, from(item.index, trail))
				end
			end
		end
		for _, sink in found.amounts do
			if next(sink.known.params) and sink.known.counts and not sink.keyed and not isAdmin and not isChecked then
				report("client-amount", tokens[sink.index].line, { why = Rules.amountWhy[sink.need] })
			end
		end

		for _, kind in PICKS do
			if not isAdmin and not Follow.proves(func.record, kind, context) then
				local direct = if kind == "hit" then found.hits elseif kind == "item" then found.items elseif kind == "kick" then found.kicks else found.deletes
				for _, sink in direct do
					if not (sink.key and not next(sink.params)) and not (kind == "hit" and seen["client-amount:" .. tokens[sink.index].line]) then
						report(RULE_FOR[kind], tokens[sink.index].line)
					end
				end
				for _, pick in found.picks do
					local need, trail = Follow.reaches(pick.call, pick.argument, kind, file, context)
					if need and not pick.checks[need] and not (kind == "hit" and seen["client-amount:" .. tokens[pick.index].line]) then
						report(RULE_FOR[kind], tokens[pick.index].line, nil, nil, from(pick.index, trail))
					end
				end
			end
		end

		-- "actions[name](player, ...)": the player can reach every function in that table.
		for index = func.first, func.last do
			local looped = if isName(index) and code(index + 1) == "(" and code(index - 1) ~= "." and code(index - 1) ~= ":" then script.loopTable[code(index) :: string] else nil
			if looped or code(index) == "[" and isName(index - 1) and isName(index + 1) then
				local owner = looped or code(index - 1) :: string
				for _, other in script.functions do
					if other.owner == owner and other ~= func then
						checkHandler(other, if other.params[1] == "self" then 2 elseif PLAYER_NAMES[other.params[1] or ""] then 1 else 0, limited or Follow.has(func.record, "limits", context), isAdmin or Follow.proves(func.record, "kick", context))
					end
				end
				local module = script.aliases[owner]
				if module and context and not looped and code(endOf(index) + 1) == "(" then
					for name in context.byModule[module] or {} do
						checkElsewhere(index, { name = name, module = module, receiver = owner, colon = false, guess = nil, money = false, key = nil, shift = 0 })
					end
				end
			end
		end

		if #shows > 0 then
			-- Only fix the simple case: one parameter that holds the text itself.
			local param, simple = nil, true
			for _, sink in shows do
				simple = simple and sink.known.text == "text" and not sink.known.field
				for index in sink.known.params do
					simple = simple and (param == nil or param == index)
					param = index
				end
			end
			local edits = nil
			if simple and trusted == 1 and param and func.params[1] ~= "..." and func.params[param] ~= "..." then
				local name, player = func.params[param], func.params[1]
				edits = withHelpers(startOf(func, { `{name} = ChatRules_filter({player}, {name}, "{name}")`, `if not {name} then return end` }), true)
			end
			for _, sink in shows do
				report("unfiltered-text", tokens[sink.index].line, nil, edits, from(sink.index, sink.trail))
			end
			return
		end

		if #func.params < 2 or limited or not Follow.has(func.record, "filters", context) then
			return
		end
		if not Follow.has(func.record, "limits", context) then
			local player = func.params[1]
			local edits = if player ~= "..." and trusted == 1 then withHelpers(startOf(func, { `if ChatRules_tooSoon({player}, "{func.params[2]}") then return end` }), false) else nil
			report("no-minute-limit", func.line, nil, edits)
			return
		end
		local used = namesUsed(func)
		for index = 1, #tokens do
			local value = tokens[index + 2]
			local number = if code(index + 1) == "=" and value and value.kind == "number" then tonumber(value.value) else nil
			if number and number < 60 and isName(index) and used[code(index) :: string] and Analysis.hasWord(code(index) :: string, Analysis.LIMIT_WORDS) and code(index + 3) ~= "*" then
				report("short-limit", tokens[index].line, nil, { { first = value.first, last = value.last, text = "60", line = value.line, old = value.value } })
			end
		end
	end

	-- Visits the function that starts at `start`, even if it is wrapped, as in debounce(function() ... end).
	local function visitAt(start: number, visit: (any) -> (), visitElsewhere: ((number) -> ())?)
		local func = script.functionAt[start]
		if func then
			visit(func)
			return
		end
		local last = start
		while code(last + 1) == "." or code(last + 1) == ":" do
			last += 2
		end
		if not isName(last) then
			return
		end
		if code(last + 1) == "(" then
			for _, range in script.values(last + 2, endOf(last + 1) - 1) do
				local inner = script.functionAt[range.first] or script.functionNamed[code(range.last) or ""]
				if inner then
					visit(inner)
				end
			end
		elseif script.functionNamed[code(last) :: string] then
			visit(script.functionNamed[code(last) :: string])
		elseif last == start and script.loopTable[code(last) :: string] then
			-- for name, handler in handlers do remotes[name].OnServerEvent:Connect(handler) end
			local holder = script.loopTable[code(last) :: string]
			for _, other in script.functions do
				if other.owner == holder then
					visit(other)
				end
			end
			for _, at in if visitElsewhere then script.refs[holder] or {} else {} do
				(visitElsewhere :: any)(at)
			end
		elseif visitElsewhere then
			visitElsewhere(last)
		end
	end
	-- Finds the functions given to an event or callback, such as OnServerEvent:Connect(f).
	local function handlersOf(event: string, visit: (any) -> (), visitElsewhere: ((number) -> ())?)
		local aliases: { [string]: boolean } = {}
		for index = 1, if script.mentions[event] then #tokens else 0 do
			local isEvent = code(index) == event and code(index - 1) == "."
			if isEvent and code(index + 1) ~= ":" and code(index + 1) ~= "=" then
				-- local event = remote.OnServerEvent
				local first = index
				while code(first - 1) == "." and isName(first - 2) do
					first -= 2
				end
				if code(first - 1) == "=" and isName(first - 2) then
					aliases[code(first - 2) :: string] = true
				end
			elseif isEvent or (isName(index) and aliases[code(index) :: string]) then
				if code(index + 1) == ":" and code(index + 3) == "(" then
					visitAt(index + 4, visit, visitElsewhere)
				elseif isEvent and code(index + 1) == "=" then
					visitAt(index + 2, visit, visitElsewhere)
				end
			end
		end
	end
	for _, event in { "OnServerEvent", "OnServerInvoke" } do
		handlersOf(event, checkHandler, function(index)
			checkElsewhere(index, referenceTo(index))
		end)
	end

	-- "Router.on('Rename', function(player, text) ... end)", where Router runs it when a message arrives.
	for index = 1, #tokens do
		local name = code(index)
		local own = if isName(index) then script.functionNamed[name :: string] else nil
		-- With LocalPlayer it's a script on the player's device, which hears the server and not the players.
		if isName(index) and code(index + 1) == "(" and code(index - 1) ~= "function" and not script.mentions.LocalPlayer and ((context and context.registrars[name :: string]) or (own and own.record.registers)) then
			local call = script.callAt(index)
			local records, exact = Follow.candidates(call, file, context)
			for _, record in records do
				exact = exact or record.registers ~= nil and #records == 1
			end
			for _, record in if exact then records else {} do
				local limited, isChecked = record.file.limited, false
				for _, item in if context and record.module then context.before[record.module] or {} else {} do
					limited = limited or (if item.record then Follow.has(item.record, "limits", context) else Follow.callHas(item.call :: any, "limits", item.file, context))
					isChecked = isChecked or (if item.record then Follow.has(item.record, "inspects", context) else Follow.callHas(item.call :: any, "inspects", item.file, context))
				end
				local arguments = script.values(index + 2, endOf(index + 1) - 1)
				for at = index + 2, if limited then 0 else endOf(index + 1) do
					limited = limited or (isName(at) and code(at + 1) == "=" and Analysis.hasWord(code(at) :: string, { "limit", "cooldown", "rate" }))
				end
				for param in record.registers or {} do
					local range = arguments[param + (if call.colon and not record.method then -1 elseif record.method and not call.colon then 1 else 0)]
					if range and code(range.first) == "{" then
						local at = range.first
						while at < range.last do
							at += 1
							if script.functionAt[at] then
								checkHandler(script.functionAt[at], 1, limited, nil, isChecked)
								at = script.functionAt[at].last
							end
						end
					elseif range and script.aliases[code(range.first) or ""] and range.first == range.last and context then
						local owner = script.aliases[code(range.first) :: string]
						for handler in context.byModule[owner] or {} do
							checkElsewhere(range.first, { name = handler, module = owner, receiver = owner, colon = false, guess = nil, money = false, key = nil, shift = 0 })
						end
					elseif range then
						visitAt(range.first, function(func)
							checkHandler(func, 1, limited, nil, isChecked)
						end, function(at)
							checkElsewhere(at, referenceTo(at))
						end)
					end
				end
			end
		end
	end

	-- A script loaded by a loop such as "commands[module.Name] = require(module)", then run for players.
	if context and module and next(context.dispatched) and not context.required[module] then
		for _, func in script.functions do
			local isShared = func.owner ~= nil or script.inTable[func.start]
			if isShared and context.dispatched[func.name or ""] or context.dispatched["*"] and file.whole == func.record then
				local gate = context.dispatchField
				checkHandler(func, if func.params[1] == "self" then 2 else 1, context.dispatchLimited, context.dispatchChecked or (gate ~= nil and script.mentions[gate] == true))
			end
		end
	end

	-- Popular networking libraries have their own ways to listen to players.
	for _, func in script.functions do
		if func.owner == "Client" and func.method and #func.params >= 2 then
			checkHandler(func) -- Knit: function Service.Client:Rename(player, text)
		end
	end
	for index = 1, #tokens do
		local separator = code(index - 1)
		if isName(index) and code(index + 1) == "(" and (separator == ":" or separator == ".") and LISTENS[string.lower(code(index) :: string)] then
			local at, isNetwork = index - 2, false
			while isName(at) do
				local name = string.lower(code(at) :: string)
				isNetwork = isNetwork or name == "client" or string.find(name, "^net") ~= nil or Analysis.hasWord(name, { "network", "remote", "bridge", "packet" })
				if code(at - 1) ~= "." and code(at - 1) ~= ":" then
					break
				end
				at -= 2
			end
			if isNetwork then
				local cursor, last = index + 2, endOf(index + 1)
				while cursor < last do
					local func = script.functionAt[cursor]
					if func then
						if #func.params >= 2 and PLAYER_NAMES[string.lower(func.params[1])] then
							checkHandler(func)
						end
						cursor = func.last
					end
					cursor += 1
				end
			end
		end
	end

	Hidden.check(script, source, context, report)
	Bugs.check(script, source, context, report, insertAfter)
	if context then
		Links.check(script, context, module, report)
	end

	-- Old features and the 2027 changes --------------------------------------------------------

	for index, token in tokens do
		local value, previous = code(index), code(index - 1)
		if value == "GetChatForUserAsync" and previous == ":" then
			report("blank-filter", token.line, nil, { { first = token.first, last = token.last, text = "GetNonChatStringForUserAsync", line = token.line, old = token.value } })
		elseif token.kind == "string" and token.value == "Motor6D" and previous == "(" and JOINT_SEARCHES[code(index - 2) or ""] then
			report("feb-2027", token.line)
		elseif (value == "C0" or value == "C1") and previous == "." and code(index + 1) == "=" and (AVATAR_JOINTS[code(index - 2) or ""] or AVATAR_JOINTS[script.nameEnding(index - 2) or ""]) then
			report("feb-2027", token.line)
		elseif value == "Chat" and previous == ":" and code(index + 1) == "(" then
			report("old-chat-call", token.line)
		elseif token.kind == "string" and token.value == "ChatMakeSystemMessage" and previous == "(" and code(index - 2) == "SetCore" then
			report("old-chat-call", token.line)
		elseif value == "SendAsync" and previous == ":" then
			report("may-2027", token.line, { todo = Rules.laterTodo.SendAsync })
		elseif (value == "Chatted" or value == "OnIncomingMessage" or value == "PrefixText") and previous == "." then
			report("may-2027", token.line, { todo = Rules.laterTodo[value :: string] })
		end
	end
	local function checkMessageReads(func, name: string)
		for index = func.first, func.last do
			local field = code(index + 2)
			if code(index) == name and code(index - 1) ~= "." and code(index + 1) == "." and (field == "Text" or field == "Translation") then
				report("may-2027", tokens[index].line, { todo = Rules.laterTodo[field :: string] })
			end
		end
	end
	for _, event in MESSAGE_HOOKS do
		handlersOf(event, function(func)
			if func.params[1] then
				checkMessageReads(func, func.params[1])
			end
		end)
	end
	for _, func in script.functions do
		for index, kind in func.types do
			if kind == "TextChatMessage" then
				checkMessageReads(func, func.params[index])
			end
		end
	end

	table.sort(findings, function(a, b)
		if a.line ~= b.line then
			return (a.line or 0) < (b.line or 0)
		end
		return a.rule < b.rule
	end)
	return findings
end

return Checker
end)()

local FixerModule = (function()
-- Applies a finding's fix to a copy of the script's text. It never touches the game itself.

local Checker = CheckerModule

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
function Fixer.apply(source: string, finding: any, context): string?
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

function Fixer.preview(finding: any): string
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

function Fixer.askAI(source: string, finding: any): string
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
end)()

local ReportModule = (function()
-- Turns findings into groups, a one-line summary and plain text.

local Report = {}

local Rules = RulesModule

local MANY = 3
local ORDER = {}
for index, label in Rules.labels do
	ORDER[label.name] = index
end

type Place = { where: string?, line: number?, target: any, finding: any }
-- `meet` is one line where many of the problems in a group come together.
type Meet = { where: string, line: number, count: number, target: any }
type Group = { label: string, title: string, why: string, todo: string, places: { Place }, meet: Meet? }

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
end)()

-- The Studio window. The only thing here that changes the game is replaceSource, which runs when the
-- person presses "Apply this fix" or "Undo last fix".

local ScriptEditorService = game:GetService("ScriptEditorService")
local TextChatService = game:GetService("TextChatService")
local RunService = game:GetService("RunService")

local Checker = CheckerModule
local Fixer = FixerModule
local Report = ReportModule

local PLACES_TO_SCAN = {
	"Workspace", "ReplicatedFirst", "ReplicatedStorage", "ServerScriptService", "ServerStorage",
	"StarterGui", "StarterPack", "StarterPlayer", "Chat", "TextChatService", "Lighting", "SoundService", "Teams",
	-- Nobody normally puts scripts in these, which makes them good places to hide one.
	"MaterialService", "JointsService", "LocalizationService", "TestService", "InsertService", "Players",
}
local SECONDS_PER_STEP = 0.03
local PLACES_SHOWN = 20
local LABEL_COLORS = {
	["Fix this"] = Color3.fromRGB(190, 50, 45),
	["Hackable"] = Color3.fromRGB(150, 45, 130),
	["Hidden code"] = Color3.fromRGB(95, 60, 160),
	["Bug"] = Color3.fromRGB(165, 75, 20),
	["Check this"] = Color3.fromRGB(140, 90, 0),
	["February 2027"] = Color3.fromRGB(20, 110, 120),
	["May 2027"] = Color3.fromRGB(46, 111, 204),
}

local toolbar = plugin:CreateToolbar("Chat Rule Checker")
local openButton = toolbar:CreateButton("ChatRuleCheckerOpen", "Find chat rule problems, hackable code, hidden code and serious bugs", "", "Check chat rules")
openButton.ClickableWhenViewportHidden = true

local widget = plugin:CreateDockWidgetPluginGuiAsync(
	"ChatRuleChecker",
	DockWidgetPluginGuiInfo.new(Enum.InitialDockState.Right, false, false, 380, 560, 280, 240)
)
widget.Title = "Chat Rule Checker"

-- Window ----------------------------------------------------------------------

local themed: { { object: any, property: string, color: Enum.StudioStyleGuideColor } } = {}
local function useTheme(object: any, property: string, color: Enum.StudioStyleGuideColor)
	object[property] = settings().Studio.Theme:GetColor(color)
	table.insert(themed, { object = object, property = property, color = color })
end

local function newText(className: string, text: string, size: number, parent: Instance, order: number): any
	local label = Instance.new(className) :: any
	label.BackgroundTransparency = 1
	label.BorderSizePixel = 0
	label.Size = UDim2.fromScale(1, 0)
	label.AutomaticSize = Enum.AutomaticSize.Y
	label.Font = Enum.Font.SourceSans
	label.TextSize = size
	label.TextWrapped = true
	label.TextXAlignment = Enum.TextXAlignment.Left
	label.TextYAlignment = Enum.TextYAlignment.Top
	label.LayoutOrder = order
	label.Text = text
	label.Parent = parent
	useTheme(label, "TextColor3", Enum.StudioStyleGuideColor.MainText)
	return label
end

local function addList(parent: Instance, gap: number)
	local layout = Instance.new("UIListLayout")
	layout.SortOrder = Enum.SortOrder.LayoutOrder
	layout.Padding = UDim.new(0, gap)
	layout.Parent = parent
end

local function addPadding(parent: Instance, amount: number)
	local padding = Instance.new("UIPadding")
	padding.PaddingTop = UDim.new(0, amount)
	padding.PaddingBottom = UDim.new(0, amount)
	padding.PaddingLeft = UDim.new(0, amount)
	padding.PaddingRight = UDim.new(0, amount)
	padding.Parent = parent
end

local page = Instance.new("ScrollingFrame")
page.Size = UDim2.fromScale(1, 1)
page.BorderSizePixel = 0
page.ScrollBarThickness = 8
page.CanvasSize = UDim2.new()
page.AutomaticCanvasSize = Enum.AutomaticSize.Y
page.ScrollingDirection = Enum.ScrollingDirection.Y
page.Parent = widget
useTheme(page, "BackgroundColor3", Enum.StudioStyleGuideColor.MainBackground)
addList(page, 10)
addPadding(page, 12)

local function newButton(text: string, order: number, main: boolean): any
	local button = newText("TextButton", text, 18, page, order)
	button.BackgroundTransparency = 0
	button.AutoButtonColor = true
	button.TextXAlignment = Enum.TextXAlignment.Center
	addPadding(button, 8)
	useTheme(button, "BackgroundColor3", if main then Enum.StudioStyleGuideColor.DialogMainButton else Enum.StudioStyleGuideColor.Button)
	useTheme(button, "TextColor3", if main then Enum.StudioStyleGuideColor.DialogMainButtonText else Enum.StudioStyleGuideColor.ButtonText)
	return button
end

local checkButton = newButton("Check my game", 1, true)
local status = newText("TextLabel", "Finds places that may break Roblox's chat rules, hackable code, hidden code and serious bugs. It never changes anything without asking you.", 17, page, 2)
local undoButton = newButton("Undo last fix", 3, false)
undoButton.Visible = false
local results = Instance.new("Frame")
results.BackgroundTransparency = 1
results.Size = UDim2.fromScale(1, 0)
results.AutomaticSize = Enum.AutomaticSize.Y
results.LayoutOrder = 4
results.Parent = page
addList(results, 10)

-- Results ---------------------------------------------------------------------

type Change = { target: any, before: string, after: string }
local changes: { Change } = {}
-- `known` is what we remember about one script, so it can be learned again after a fix.
type Known = { target: any, source: string, path: string, file: any }
local current = { findings = {} :: { any }, scripts = 0, unread = 0, context = Checker.newContext(), known = {} :: { [any]: Known } }
local showResults

-- Findings the person said to ignore, kept for each game in Studio's own settings, not in the game.
local IGNORED = "ChatRuleChecker_Ignored_" .. tostring(game.GameId)
local ignored: { [string]: boolean } = {}

-- Studio shows the script's path, but a blank name would be invisible, so spell it out.
local function pathOf(object: Instance): string
	local names, at = {}, object :: Instance?
	while at and at ~= game do
		table.insert(names, 1, if string.find(at.Name, "%S") then at.Name else "(blank name)")
		at = at.Parent
	end
	return table.concat(names, ".")
end

-- Replaces a script's text, but only if it is still exactly what we expect.
local function replaceSource(target: any, expected: string, text: string): boolean
	local matched = false
	local ok = pcall(function()
		ScriptEditorService:UpdateSourceAsync(target, function(old)
			matched = old == expected
			return if matched then text else nil
		end)
	end)
	return ok and matched
end

local function checkOne(item: Known): { any }
	local found = Checker.checkScript(item.source, current.context, item.target.Name, item.path, item.target)
	for _, finding in found do
		(finding :: any).where = item.path;
		(finding :: any).target = item.target
	end
	return found
end
local function learn(item: Known)
	item.file = Checker.collect(item.source, current.context, item.target.Name, item.path, item.target)
end

-- Learns and checks one script again after its text changed, along with every script whose problem
-- passes through it, and keeps all other results.
local function refresh(target: any, source: string, message: string)
	local changed = current.known[target]
	changed.source = source
	if changed.file then
		Checker.forget(current.context, changed.file)
	end
	learn(changed)
	local again = { [target] = changed }
	for _, finding in current.findings do
		for _, step in finding.path or {} do
			if step.target == target then
				again[finding.target] = current.known[finding.target]
			end
		end
	end
	local kept = {}
	for _, finding in current.findings do
		if not again[finding.target] or not finding.line then
			table.insert(kept, finding)
		end
	end
	for _, item in again do
		for _, finding in checkOne(item) do
			table.insert(kept, finding)
		end
	end
	current.findings = kept
	showResults()
	status.Text = message .. " " .. status.Text
end

undoButton.Activated:Connect(function()
	local change = table.remove(changes)
	undoButton.Visible = #changes > 0
	if not change then
		return
	end
	if replaceSource(change.target, change.after, change.before) then
		refresh(change.target, change.before, "Undone.")
	else
		status.Text = "Couldn't undo: that script was edited after the fix. Your edits are still there."
	end
end)

local function openPlace(place)
	local target = place.target
	if not target or not target.Parent then
		status.Text = "That item isn't in the game any more. Check again to refresh the list."
		return
	end
	if target:IsA("LuaSourceContainer") and place.line then
		local options = { HighlightRange = { Start = { Line = place.line, Character = 1 }, End = { Line = place.line, Character = 1 } } }
		local ok, opened, problem = pcall(function()
			return ScriptEditorService:OpenScriptDocumentAsync(target, options)
		end)
		if not ok or not opened then
			status.Text = "Studio couldn't open that script: " .. tostring(if ok then problem else opened)
		end
	else
		game:GetService("Selection"):Set({ target })
	end
end

local function clearResults()
	for _, child in results:GetChildren() do
		if not child:IsA("UIListLayout") then
			child:Destroy()
		end
	end
	-- Forget the removed labels, so a theme change doesn't touch them.
	for index = #themed, 1, -1 do
		local object = themed[index].object
		if object ~= page and not object:IsDescendantOf(page) then
			table.remove(themed, index)
		end
	end
end

-- A box of text the person can read or copy, with buttons under it.
local function newBox(parent: Instance, order: number): any
	local box = newText("TextBox", "", 14, parent, order)
	box.Visible = false
	box.ClearTextOnFocus = false
	box.TextEditable = false
	box.MultiLine = true
	return box
end
local function newLink(text: string, parent: Instance, order: number, onClick: () -> ()): any
	local link = newText("TextButton", text, 16, parent, order)
	useTheme(link, "TextColor3", Enum.StudioStyleGuideColor.LinkText)
	link.Activated:Connect(onClick)
	return link
end
local function selectAll(box: any, text: string)
	-- Plugins can't write to the clipboard, so show the text already selected.
	box.Text = text
	box.Visible = true
	box:CaptureFocus()
	box.SelectionStart = 1
	box.CursorPosition = #text + 1
end

local function readSource(target: any): string?
	local ok, source = pcall(function()
		return ScriptEditorService:GetEditorSource(target)
	end)
	return if ok then source else nil
end

-- The "Fix it" or "Ask your AI" part under one place.
local function addHelp(place, parent: Instance, order: number)
	local finding, target = place.finding, place.target
	local area = Instance.new("Frame")
	area.BackgroundTransparency = 1
	area.Size = UDim2.fromScale(1, 0)
	area.AutomaticSize = Enum.AutomaticSize.Y
	area.LayoutOrder = order
	area.Parent = parent
	addList(area, 4)
	if finding.code then
		newText("TextLabel", finding.code, 14, area, -100).Font = Enum.Font.Code
	end
	-- Every script the problem passes through on its way, each one a click away.
	for index, step in finding.path or {} do
		if index > 1 then
			newLink("    " .. Report.stepText(step), area, index * 2 - 100, function()
				openPlace({ target = step.target, line = step.line })
			end)
			newText("TextLabel", "    " .. step.code, 14, area, index * 2 - 99).Font = Enum.Font.Code
		end
	end
	newLink("    Ignore", area, 6, function()
		ignored[Report.key(finding)] = true
		plugin:SetSetting(IGNORED, ignored)
		showResults()
	end)
	if not place.line then
		return
	end
	local box
	if finding.edits then
		local apply, cancel
		local function setOpen(open: boolean)
			box.Visible, apply.Visible, cancel.Visible = open, open, open
		end
		newLink("    Fix it", area, 1, function()
			box.Text = Fixer.preview(finding)
			setOpen(true)
		end)
		box = newBox(area, 3)
		apply = newLink("    Apply this fix", area, 4, function()
			local source = readSource(target)
			local fixed = if source then Fixer.apply(source, finding, current.context) else nil
			if source and fixed and replaceSource(target, source, fixed) then
				table.insert(changes, { target = target, before = source, after = fixed })
				undoButton.Visible = true
				refresh(target, fixed, "Fixed. Playtest it to make sure it works.")
			else
				setOpen(false)
				status.Text = "Nothing was changed: the script may have changed since the check. Check your game again."
			end
		end)
		cancel = newLink("    Cancel", area, 5, function()
			setOpen(false)
		end)
		setOpen(false)
	else
		box = newBox(area, 3)
	end
	newLink("    Ask your AI", area, 2, function()
		local source = readSource(target)
		if source then
			selectAll(box, Fixer.askAI(source, finding))
			status.Text = "Press Ctrl+C (Cmd+C on Mac), then paste it into your AI."
		end
	end)
end

function showResults()
	clearResults()
	local findings, scripts, unread = {}, current.scripts, current.unread
	local hidden = 0
	for _, finding in current.findings do
		if ignored[Report.key(finding)] then
			hidden += 1
		else
			table.insert(findings, finding)
		end
	end
	status.Text = Report.summary(findings, scripts, unread)
	if hidden > 0 then
		newLink(`{hidden} ignored. Show them again`, results, 998, function()
			ignored = {}
			plugin:SetSetting(IGNORED, ignored)
			showResults()
		end)
	end
	for order, group in Report.group(findings) do
		local card = Instance.new("Frame")
		card.Size = UDim2.fromScale(1, 0)
		card.AutomaticSize = Enum.AutomaticSize.Y
		card.BorderSizePixel = 0
		card.LayoutOrder = order
		card.Parent = results
		useTheme(card, "BackgroundColor3", Enum.StudioStyleGuideColor.InputFieldBackground)
		addList(card, 4)
		addPadding(card, 10)

		local tag = newText("TextLabel", `{group.label} ({#group.places})`, 16, card, 1)
		tag.Font = Enum.Font.SourceSansBold
		tag.TextColor3 = Color3.new(1, 1, 1)
		table.remove(themed) -- The tag keeps white text in every theme.
		tag.BackgroundTransparency = 0
		tag.BackgroundColor3 = LABEL_COLORS[group.label]
		addPadding(tag, 4)
		newText("TextLabel", group.title, 19, card, 2).Font = Enum.Font.SourceSansBold
		newText("TextLabel", group.why, 16, card, 3)
		newText("TextLabel", "What to do: " .. group.todo, 16, card, 4)
		local meet = group.meet
		if meet then
			newLink(Report.meetText(meet), card, 5, function()
				openPlace(meet)
			end)
		end
		for index, place in group.places do
			if index > PLACES_SHOWN then
				newText("TextLabel", `and {#group.places - PLACES_SHOWN} more (use Copy report to see all)`, 16, card, 5 + index * 2)
				break
			end
			newLink(Report.placeText(place), card, 5 + index * 2, function()
				openPlace(place)
			end)
			addHelp(place, card, 6 + index * 2)
		end
	end
	if #findings > 0 then
		local box = newBox(results, 1000)
		newLink("Copy report", results, 999, function()
			selectAll(box, Report.toText(findings, scripts, unread))
			status.Text = "Press Ctrl+C (Cmd+C on Mac) to copy the report."
		end)
	end
end

-- Scan ------------------------------------------------------------------------

local function scan()
	local place = { chatVersion = TextChatService.ChatVersion.Name, adminTools = {}, textBoxes = {}, oddNames = {}, unread = {} }
	local targets: { [string]: Instance } = { TextChatService = TextChatService }
	local sources: { Known } = {}
	local numbers: { [string]: boolean } = {}
	ignored = plugin:GetSetting(IGNORED) or {}
	local started = os.clock()
	-- Big games take a while, so let Studio breathe between small pieces of work.
	local function breathe(message: string)
		if os.clock() - started > SECONDS_PER_STEP then
			status.Text = message
			task.wait()
			started = os.clock()
		end
	end
	local function note(list: { string }, object: Instance)
		local path = pathOf(object)
		table.insert(list, path)
		targets[path] = object
	end

	for _, serviceName in PLACES_TO_SCAN do
		local ok, service = pcall(function()
			return game:GetService(serviceName)
		end)
		for _, object in if ok then service:GetDescendants() else {} do
			breathe(`Reading... {#sources} scripts so far`)
			if object:IsA("ValueBase") and (object:IsA("IntValue") or object:IsA("NumberValue") or object:IsA("StringValue")) then
				-- A back door can keep its asset number in a value object instead of in the code.
				if string.find(tostring((object :: any).Value), "^%d%d%d%d%d%d+$") then
					numbers[object.Name] = true
				end
			elseif object:IsA("TextBox") then
				note(place.textBoxes, object)
			elseif Checker.isAdminTool(object.Name) and not (object.Parent and Checker.isAdminTool(object.Parent:GetFullName())) then
				note(place.adminTools, object)
			end
			if object:IsA("LuaSourceContainer") then
				if Checker.isSuspiciousName(object.Name) then
					note(place.oddNames, object)
				end
				local source = readSource(object)
				if source then
					table.insert(sources, { target = object, source = source, path = pathOf(object), file = nil })
				else
					note(place.unread, object)
				end
			end
		end
	end

	-- First learn what every function does, then check each script knowing that.
	local context = Checker.newContext()
	context.numbers = numbers
	current = { findings = {}, scripts = 0, unread = 0, context = context, known = {} }
	for index, item in sources do
		breathe(`Learning how your scripts connect... {index} of {#sources}`)
		pcall(learn, item)
		current.known[item.target] = item
	end
	for index, item in sources do
		breathe(`Checking... {index} of {#sources}`)
		local ok, found = pcall(checkOne, item)
		if ok then
			current.scripts += 1
			for _, finding in found do
				table.insert(current.findings, finding)
			end
		else
			note(place.unread, item.target)
		end
	end
	current.unread = #place.unread
	for _, finding in Checker.checkPlace(place) do
		(finding :: any).target = targets[finding.where :: string]
		table.insert(current.findings, finding)
	end
end

local busy = false
checkButton.Activated:Connect(function()
	if busy then
		return
	end
	if RunService:IsRunning() then
		status.Text = "Stop the playtest first, then check again."
		return
	end
	busy = true
	clearResults()
	status.Text = "Checking..."
	local ok, problem = pcall(scan)
	if ok then
		showResults()
	else
		status.Text = "The check stopped because of an error: " .. tostring(problem)
	end
	busy = false
end)

openButton.Click:Connect(function()
	widget.Enabled = not widget.Enabled
end)
widget:GetPropertyChangedSignal("Enabled"):Connect(function()
	openButton:SetActive(widget.Enabled)
end)
openButton:SetActive(widget.Enabled)

local themeChanged = settings().Studio.ThemeChanged:Connect(function()
	for _, item in themed do
		item.object[item.property] = settings().Studio.Theme:GetColor(item.color)
	end
end)
plugin.Unloading:Connect(function()
	themeChanged:Disconnect()
end)
