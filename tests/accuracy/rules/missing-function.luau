--@@ found
local Shop = require(game.ReplicatedStorage.Shop)
Shop.Opn()
--@@@ ReplicatedStorage.Shop
local Shop = {}
function Shop.Open() end
return Shop
--@@ quiet: right name
local Shop = require(game.ReplicatedStorage.Shop)
Shop.Open()
--@@@ ReplicatedStorage.Shop
local Shop = {}
function Shop.Open() end
return Shop
--@@ quiet: existence
local Shop = require(game.ReplicatedStorage.Shop)
if Shop.Opn then Shop.Opn() end
--@@@ ReplicatedStorage.Shop
local Shop = {}
function Shop.Open() end
return Shop
