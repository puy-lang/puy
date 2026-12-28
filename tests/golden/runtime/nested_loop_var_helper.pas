program NestedLoopVarHelper;

// A nested routine, and an anonymous method written before the loop, may call the helpers of the
// standard library on a variable the enclosing routine uses as a loop variable: they do not
// write `Self` (semantics.md 4.9)

uses
  System.SysUtils;

type
  TItem = record
    Name: string;
  end;

  // `ToUpper` on a string is still the method the standard library declares
  TOwnHelper = record helper(TStringHelper) for string
    function Own: string;
  end;

function TOwnHelper.Own: string;
begin
  Result := '<' + Self + '>';
end;

procedure P;
var
  S: string;
  I: Integer;
  C: Char;
  D: TDateTime;
  T: TItem;
  F: TProc;

  procedure Show;
  begin
    WriteLn(S.ToUpper, ' ', S.Length, ' ', S.Chars[0]);
  end;

  procedure ShowI;
  begin
    WriteLn(I.ToString.PadLeft(3));
  end;

  procedure ShowC;
  begin
    WriteLn(C.IsDigit);
  end;

  procedure ShowDate;
  begin
    WriteLn(D.Year);
  end;

  procedure ShowField;
  begin
    WriteLn(T.Name.ToUpper);
  end;

begin
  S := '';
  F := procedure begin WriteLn(S.ToLower) end;
  for S in ['XY', 'Z'] do
    F();
  for S in ['ab', 'cde'] do
    Show;
  for I := 9 to 10 do
    ShowI;
  for C in 'x1' do
    ShowC;
  for D in [EncodeDate(2026, 1, 2)] do
    ShowDate;
  T := Default(TItem);
  T.Name := 'item';
  for T in [T] do
    ShowField;
end;

begin
  P;
end.
