BASE = 10

def compute(x: int) -> int:
    result = BASE + x
    try:
        result = result * 2
    finally:
        result = result + 1
    return result

print(compute(5))
print(True)
print(False)
