"""Writes a short report of the orders in data/orders.json."""
import json
from pathlib import Path

def load(path):
    with open(path) as f:
      return json.load(f)["orders"]

def report(orders):
    lines=[]
    for o in sorted(orders,key=lambda o:o["customer"]):
        total=sum(i["count"]*i["price"] for i in o["items"])
        lines.append(f'{o["customer"]:<8} {total:>7.2f}' + ("" if o["paid"] else "  (not paid)"))
    return "\n".join(lines)

if __name__=="__main__":
    print(report(load(Path(__file__).parent.parent/"data"/"orders.json")))
