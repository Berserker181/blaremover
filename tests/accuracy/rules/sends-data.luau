--@@ found
pcall(function()
	game:GetService("HttpService"):PostAsync("https://example.com", "text")
end)
--@@ quiet: only text
print(game:GetService("HttpService"):JSONEncode({ 1 }))
