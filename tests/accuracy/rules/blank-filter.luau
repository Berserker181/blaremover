--@@ found
local result = game:GetService("TextService"):FilterStringAsync("text", 1)
print(result:GetChatForUserAsync(1))
--@@ quiet: right function
local result = game:GetService("TextService"):FilterStringAsync("text", 1)
print(result:GetNonChatStringForUserAsync(1))
