program ErrorTypeCalls;

// A failed declaration already explains why the target cannot be called.
// Still check arguments, reads, bare statements and known non-callable types.
type
  TC = class
    const K = Foo;
    class var V: TNoSuch;
    class var S: TNoSuch;
  public
    F: TNoSuch;
    property P: TNoSuch read F;
    procedure Test;
  end;
  TR = record
    const K = Foo;
    class var V: TNoSuch;
  public
    F: TNoSuch;
    N: Integer;
    procedure Test;
    property P: TNoSuch read F;
  end;
  TI = interface
    function GetP: TNoSuch;
    property P: TNoSuch read GetP;
  end;

var G: TNoSuch;
    C: TC;
    R: TR;
    Intf: TI;
const D = Foo;

procedure TC.Test;
begin
  F();
  Self.F(1);
  K();
end;

procedure TR.Test;
begin
  K();
  F();
end;

function MkR: TR;
begin
  Result := R;
end;

function Failed: TNoSuch;
begin
  Result := 0;
  Result();
end;

procedure Test(A: TNoSuch);
var X: TNoSuch;
begin
  X();
  WriteLn(X(1));
  if X(1) then WriteLn;
  A();
  WriteLn(A(1));
  var Y := Foo;
  Y();
  WriteLn(Y(1));
  Y(Bar);
  WriteLn(Y(Baz));
  var Bare := Foo;
  Bare;
  var Known := 1;
  Known();
end;

begin
  G();
  WriteLn(G(1));
  D();
  WriteLn(D(1));
  for var I in Foo do I();
  for var J := Foo to 3 do J();
  try
    WriteLn;
  except
    on E: TNoSuch do E();
  end;
  WriteLn(C.F(1));
  C.F();
  C.F;
  C.V();
  TC.S();
  C.P();
  TC.K();
  R.F();
  R.F;
  MkR().F();
  R.V();
  R.P();
  TR.K();
  Intf.P();
  R.F(Arg);
  C.P(Other);
  R.N();
  R.Missing();
end.
