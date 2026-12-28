program RecordFieldCall;

// Distinguish non-callable fields from missing fields, even on computed receivers.
// A failed field declaration should not cause follow-up errors.
type
  TProc = procedure;
  TInner = record
    F: Integer;
  end;
  TR = record
    F: Integer;
    G: TInner;
    Bad: TMissing;
    P: TProc;
  end;
var
  R: TR;
  A: array[0..0] of TR;

function MkR: TR;
begin
  Result := R;
end;

begin
  R.F();
  R.F;
  WriteLn(R.F());
  R.Nope();
  R.Nope;
  R.Bad();
  R.Bad;
  WriteLn(R.Bad());
  R.G.F();
  A[0].F();
  WriteLn(MkR().F());
  R.F(Baz);
  R.P();
  R.P;
end.
