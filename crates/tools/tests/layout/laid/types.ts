type A<T extends object = {}> = {
    readonly [K in keyof T]?: T[K] extends string ? `x-${K & string}` : never
}
interface B extends C, D {
    a?: number
    b(): void
    new (x: string): B
    [k: string]: unknown
}
enum E {
    A = 1,
    B = 'b',
    C = 1 << 2,
}
declare module 'x' {
    export const y: number
}
abstract class F<T> implements G {
    constructor(
        private readonly a: T,
        public b?: string
    ) {
        super()
    }
    abstract x(): void
    @dec() y!: number
    static z = <T>(a: T) => a as unknown as string
}
function over(a: string): void
function over(a: number): void
function over(a: any) {}
let v = <any>w,
    n = a!.b!.c,
    u: 'a' | 'b' | undefined = x satisfies Y
export type { A } from './a'
const assertIs = (x: unknown): asserts x is string => {}
