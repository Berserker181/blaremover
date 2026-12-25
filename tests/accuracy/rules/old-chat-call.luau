--@@ found
game:GetService("Chat"):Chat(workspace.Npc.Head, "Hello")
--@@ quiet: new service
game:GetService("TextChatService"):DisplayBubble(workspace.Npc.Head, "Hello")
--@@ quiet: own function
local npc = {}
function npc:Chat(words) print(words) end
npc:Chat("Hello")
