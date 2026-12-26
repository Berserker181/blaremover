--- a number that is a text
local price: number = "five"
return price
--- a text that is a number
local name: string = 5
return name
--- a yes or no
local open: boolean = "yes"
return open
--- a value that fits
local price: number, name: string, open: boolean = 5, "five", true
return price, name, open
--- an optional value that is there
local function show(name: string?)
	if name then
		return name:upper()
	end
	return "nobody"
end
return show("a"), show(nil), show()
--- an optional value that may be missing
local function show(name: string?)
	return name:upper()
end
return show
--- an optional value of another type
local function show(name: string?)
	return name
end
return show(5)
--- a union that fits
local function show(id: number | string)
	return id
end
return show(5), show("five")
--- a union that doesn't fit
local function show(id: number | string)
	return id
end
return show(true)
--- a union after a question
local function show(id: number | string)
	if type(id) == "number" then
		return id + 1
	end
	return id:upper()
end
return show(5)
--- a union before a question
local function show(id: number | string)
	return id:upper()
end
return show(5)
--- a field with a mistake in its name
type Item = { Name: string, Price: number }
local function cost(item: Item)
	return item.Prise
end
return cost
--- a field that isn't there
type Item = { Name: string, Price: number }
local function cost(item: Item)
	return item.Weight
end
return cost
--- a field that can be missing
type Item = { Name: string, Price: number? }
local function cost(item: Item)
	return item.Price or 0
end
return cost({ Name = "Bow" })
--- a table without a field
type Item = { Name: string, Price: number }
local bow: Item = { Name = "Bow" }
return bow
--- a table with a wrong field
type Item = { Name: string, Price: number }
local bow: Item = { Name = "Bow", Price = "five" }
return bow
--- a field that gets a wrong value
type Item = { Name: string, Price: number }
local function change(item: Item)
	item.Price = "five"
end
return change
--- a list
local prices: { number } = { 1, 2, 3 }
for _, price in prices do
	print(price + 1)
end
return prices
--- a list with something else
local prices: { number } = { 1, "two", 3 }
return prices
--- what a loop gives
local names: { string } = { "a", "b" }
for _, name in names do
	print(name.Price.Value)
end
return names
--- a table by names
type Prices = { [string]: number }
local prices: Prices = {}
prices.Bow = 5
return prices.Sword + 1
--- a function that gets a wrong value
local function double(n: number): number
	return n * 2
end
return double(true)
--- a function that gets a text with a number
local function double(n: number): number
	return n * 2
end
return double("5")
--- a function that gets too few values
local function add(a: number, b: number): number
	return a + b
end
return add(1)
--- a function that gets too many values
local function add(a: number, b: number): number
	return a + b
end
return add(1, 2, 3)
--- a function that gives back something else
local function name(): string
	return 5
end
return name
--- a function that gives back nothing at the end
local function name(is: boolean): string
	if is then
		return "yes"
	end
end
return name
--- several values
local function both(): (number, string)
	return 1, "one"
end
local n, s = both()
return n + 1, s:upper()
--- the second of several values
local function both(): (number, boolean)
	return 1, true
end
local n, s = both()
return n, s:upper()
--- too few of several values
local function both(): (number, string)
	return 1
end
return both
--- a function as a value
local function twice(f: (number) -> number, n: number)
	return f(f(n))
end
return twice(function(n) return n + 1 end, 5)
--- a function that isn't one
local function twice(f: (number) -> number, n: number)
	return f(f(n))
end
return twice(5, 5)
--- what a function type gives back
local function use(get: () -> boolean)
	return get() + 1
end
return use
--- any number of values
local function sum(...: number): number
	local all = 0
	for _, n in { ... } do
		all += n
	end
	return all
end
return sum(1, 2, "three" :: any)
--- any number of values with a wrong one
local function sum(...: number): number
	return select("#", ...)
end
return sum(1, 2, true)
--- a generic list
local function first<T>(list: { T }): T
	return list[1]
end
local n = first({ 1, 2 })
return n + 1
--- a generic table
type Box<T> = { Value: T }
local function open(box: Box<boolean>)
	return box.Value + 1
end
return open
--- a table that is two types at once
type Named = { Name: string }
type Priced = { Price: number }
local function show(item: Named & Priced)
	return item.Name:upper(), item.Price + 1
end
return show
--- a wrong use of two types at once
type Named = { Name: string }
type Priced = { Price: boolean }
local function show(item: Named & Priced)
	return item.Price + 1
end
return show
--- one of a few texts
type Mode = "easy" | "hard"
local mode: Mode = "easy"
return mode
--- none of a few texts
type Mode = "easy" | "hard"
local mode: Mode = "middle"
return mode
--- a cast to anything
local n = ("5" :: any) :: number
return n + 1
--- a cast that can't be
local n = "5" :: number
return n
--- a value of any type
local function use(x: any)
	return x.Anything:Goes() + 1
end
return use
--- a value of an unknown type
local function use(x: unknown)
	return x.Anything
end
return use
--- an exported type
export type Item = { Name: string }
local Items = {}
function Items.new(name: string): Item
	return { Name = name }
end
return Items.new("Bow").Name:upper()
--- an exported function that is used wrongly
local Items = {}
function Items.new(name: string, price: number)
	return { Name = name, Price = price }
end
return Items.new("Bow", true)
--- a method that is used wrongly
local Items = {}
Items.__index = Items
function Items:take(count: number)
	return count
end
return Items:take(true)
--- an object with methods
local Bow = {}
Bow.__index = Bow
type Bow = typeof(setmetatable({} :: { Arrows: number }, Bow))
function Bow.new(): Bow
	return setmetatable({ Arrows = 5 }, Bow)
end
function Bow.shoot(self: Bow)
	self.Arrows -= 1
end
local bow = Bow.new()
bow:shoot()
return bow.Arrows + 1
--- a comparison that is never true
local function use(n: number)
	return n == "five"
end
return use
--- a yes or no in a calculation
local function use(is: boolean)
	return is + 1
end
return use
--- nil in a calculation
local function use(n: number?)
	return n + 1
end
return use
--- nil that is replaced first
local function use(n: number?)
	return (n or 0) + 1
end
return use
--- nil that leaves first
local function use(n: number?)
	if n == nil then
		return 0
	end
	return n + 1
end
return use
--- a type that doesn't exist
local n: Nunber = 5
return n
--- a library that has no such function
return math.flor(1.5)
--- a variable that doesn't exist
return undefinedName
--- text that is joined with a yes or no
local function use(is: boolean)
	return "open: " .. is
end
return use
--- a call of a number
local function use(n: number)
	return n()
end
return use
