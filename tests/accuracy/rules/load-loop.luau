--@@ found
print(1)
--@@@ ReplicatedStorage.A
local B = require(script.Parent.B)
return { B = B }
--@@@ ReplicatedStorage.B
local A = require(script.Parent.A)
return { A = A }
--@@ quiet: later
print(1)
--@@@ ReplicatedStorage.A
local B = require(script.Parent.B)
return { B = B }
--@@@ ReplicatedStorage.B
return { A = function() return require(script.Parent.A) end }
