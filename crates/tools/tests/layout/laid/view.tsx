import type {P} from './p'
export const C = <T,>({a}: P<T>) => {
    const [x, set] = useState<string | null>(null)
    return <List<T> items={a as T[]} render={(i: T) => <b>{i}</b>} />
}
