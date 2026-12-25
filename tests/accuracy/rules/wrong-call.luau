--@@ found
local Shop = require(game.ReplicatedStorage.Shop)
Shop.Open(5)
--@@@ ReplicatedStorage.Shop
local Shop = {}
function Shop:Open(price) print(self, price) end
return Shop
--@@ quiet: colon
local Shop = require(game.ReplicatedStorage.Shop)
Shop:Open(5)
--@@@ ReplicatedStorage.Shop
local Shop = {}
function Shop:Open(price) print(self, price) end
return Shop
--@@ quiet: object given
local Shop = require(game.ReplicatedStorage.Shop)
Shop.Open(Shop, 5)
--@@@ ReplicatedStorage.Shop
local Shop = {}
function Shop:Open(price) print(self, price) end
return Shop
