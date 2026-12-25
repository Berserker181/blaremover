-- A small program that uses many parts of the language.
type Item = { name: string, price: number, stock: number }

local Shop = {}
Shop.__index = Shop

function Shop.new(items: { Item })
	local self = setmetatable({ items = {}, log = {}, total = 0 }, Shop)
	for index, item in ipairs(items) do
		self.items[item.name] = table.clone(item)
		self.log[index] = `added {item.name} for {item.price}`
	end
	return self
end

function Shop:sell(name: string, count: number?): (boolean, string?)
	local item = self.items[name]
	count = count or 1
	if not item then
		return false, "no such item: " .. name
	elseif item.stock < count then
		return false, string.format("only %d of %q left", item.stock, name)
	end
	item.stock -= count
	self.total += item.price * count
	return true
end

function Shop:sorted()
	local names = {}
	for name in self.items do
		table.insert(names, name)
	end
	table.sort(names, function(a, b)
		return self.items[a].price > self.items[b].price
	end)
	return names
end

local shop = Shop.new({
	{ name = "sword", price = 120, stock = 2 },
	{ name = "shield", price = 80, stock = 1 },
	{ name = "potion", price = 5.5, stock = 40 },
})

assert(shop:sell("sword"))
assert(shop:sell("potion", 10))
print(shop:sell("potion", 31))
print(shop:sell("bow"))
print(table.concat(shop:sorted(), ", "), shop.total)

local words = {}
for word, digits in ("a1 bb22 ccc333"):gmatch("(%a+)(%d+)") do
	words[word] = tonumber(digits)
end
assert(words.a == 1 and words.bb == 22 and words.ccc == 333)

local producer = coroutine.wrap(function(limit)
	local a, b = 0, 1
	while a < limit do
		coroutine.yield(a)
		a, b = b, a + b
	end
	return nil
end)
local sum = 0
local value = producer(100)
while value do
	sum += value
	value = producer()
end
print(sum)

local ok, message = xpcall(function()
	local data = buffer.create(16)
	buffer.writeu32(data, 0, 0xdeadbeef)
	assert(buffer.readu8(data, 3) == 0xde)
	return buffer.readu32(data, 14)
end, function(problem)
	return "caught: " .. tostring(problem)
end)
print(ok, message)

local weak = setmetatable({}, { __mode = "k" })
for i = 1, 100 do
	weak[{}] = i
end
assert(next(weak) ~= nil)
print(bit32.band(0xff, 0x0f), utf8.char(72, 105), math.clamp(12, 0, 10), os.time({ year = 2020, month = 1, day = 1, hour = 0 }))
