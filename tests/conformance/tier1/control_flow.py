def classify(n: int) -> str:
    match n:
        case 0:
            return "zero"
        case 1 | 2:
            return "small"
        case _:
            return "big"

total = 0
for i in range(0, 10):
    if i % 2 == 0:
        total += i

count = 3
while count > 0:
    count -= 1

print(classify(0))
print(classify(2))
print(classify(9))
print(total)
print(count)
