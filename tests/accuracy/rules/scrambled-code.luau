--@@ found
print(string.reverse("gnirtsdaol"))
--@@ quiet: number formatting
print((tostring(12345):reverse():gsub("(%d%d%d)", "%1,"):reverse()))
