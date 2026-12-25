--@@ found
while true do
	workspace.Fan.Size *= 1
end
--@@ quiet: wait
while true do
	workspace.Fan.Size *= 1
	task.wait()
end
--@@ quiet: end
while true do
	workspace.Fan.Size *= 2
	if workspace.Fan.Size.X > 100 then break end
end
