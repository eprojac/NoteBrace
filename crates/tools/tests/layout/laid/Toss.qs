namespace Acme.Chance {
    open Microsoft.Quantum.Intrinsic;
    /// # Summary
    /// Tosses.
    @EntryPoint()
    operation Toss(count: Int): Result[] is Adj + Ctl {
        mutable r = [];
        use q = Qubit();
        for i in 0..2..count - 1 {
            within {
                H(q);
            } apply {
                Message($"{count} {{no}}");
            }
            set r += [M(q) == One ? One | Zero];
            set w w/=0 <- 1;
        }
        let a = x &&& y ^^^ z;
        let b = arr[...2];
        Controlled Adjoint X([q], t);
        return r;
    }
    function Id<'T>(x: 'T, f: (Int => Unit is Adj)): 'T { return x; }
}
