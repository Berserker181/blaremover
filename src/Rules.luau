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
