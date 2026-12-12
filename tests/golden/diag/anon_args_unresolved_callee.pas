program AnonArgsUnresolvedCallee;

// An anonymous method passed to a call whose callee is not found (E0700) or not supported (E3022)
// gets no E0729 on top (objects.md 9.6): it is analyzed with the type of its own signature, so
// errors in its body are still reported. In parentheses it is called (objects.md 9.4), so it is
// still E0729 there.
uses Puy.Tasks;

type
  TBar = class
  end;

var
  N: Integer;

begin
  Foo(procedure begin end);
  TFoo.Bar(procedure begin end);
  TBar.Baz(procedure begin end);
  TThread.Create(procedure begin end);
  N := Qux(function: Integer begin Result := 1; end);
  Foo(procedure begin Undefined1; end);
  TTask.Run(procedure begin Undefined2; end);
  Foo((procedure begin end));
end.
