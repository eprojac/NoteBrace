#region top
using System;
namespace Acme.Core;
[Serializable, Obsolete("x")]
public class Cart<T> : Base, ICart where T : class, new()
{
    public string Name { get; private set; } = "";
    int[] a = new int[]{1, 2};
    public int Count => items?.Count(x => x.Ok) ?? 0;
    var p = @"C:\dir ""x"" {";
    var s = $"{Name,10:N2} and {{no}} {(ok?"a":"b")}";
    var r = $$"""
  raw "x" {{a}} {
    """;
#if DEBUG
    void Log() {
#else
    void Log(int? a) {
#endif
        s = @"""a"" b" + @"""c""  ,d";
        switch (a) {
            case 1 when b > 2:
                return;
        }
        var d = x is>3 and<5 ? 1 : -2;
        List<Dictionary<string, int>> l = new();
        fixed (char*q = &c) { *q = '{'; }
    }
#endregion
}
