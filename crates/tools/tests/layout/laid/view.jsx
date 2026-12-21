const A = ({a, b}) => (
    <div
        className="a"
        {...b}
        onClick={() => {
            go(a)
        }}
    >
        {/* a comment */}
        {a ? <b>yes</b> : null} text{'  '}<></>
        {list.map(x => (
            <Item key={x.id} {...x} />
        ))}{' '}
        &amp; more&nbsp;
    </div>
)
function B() {
    return (
        <p title='a "b"'>
            It's a long line of text that goes on and on until it is far too long for one line.
        </p>
    )
}
