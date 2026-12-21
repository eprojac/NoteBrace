#!/usr/bin/env node
'use strict'
import a, {b as c} from './a.js'
// a comment
const f = async (x, ...y) => {
    await x
    return /ab+c/gi.test(`a${x}${`b ${y}`}`)
}
let s = "it's",
    t = 'say "no"',
    u = 'plain' /* behind */
label: for (const k in o) {
    if (k) continue label
    else break
}
var i = 1,
    j
i
++j
;[1, 2].forEach(n => console.log(n))
class A extends B {
    static #p = 1
    get x() {
        return this.#p
    }
    *gen() {
        yield* other()
    }
    static {
        init()
    }
}
const obj = {a, 'b-c': 1, [d]: 2, e() {}, ...rest}
if (a) b()
else if (c) d()
else {
    e()
}
switch (x) {
    case 1:
    case 2:
        f()
        break
    default:
        g()
}
const long = first
    .second(function () {
        return 1
    })
    .third(argumentNumberOne, argumentNumberTwo)
    .fourth(x => x + 1)
a = b ? c : d ? e : f
x = (a ?? b) || (c && d)
do x--
while (x > 0)
return_ = void 0
new Foo()
/** doc
 * @param {string} a
 */
export default function (a = 1, {b, c: [d]} = {}) {
    debugger
}
