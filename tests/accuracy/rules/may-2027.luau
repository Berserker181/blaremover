--@@ found
game.Players.LocalPlayer.Chatted:Connect(function(text) print(text) end)
--@@ quiet: command
workspace.TextChatCommand.Triggered:Connect(function(source, text) print(source, text) end)
--@@ quiet: own function
local queue = {}
function queue:SendAsync(item) print(item) end
queue:SendAsync(1)
