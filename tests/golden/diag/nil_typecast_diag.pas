program NilTypecastDiag;

// `nil` converted explicitly to a type that cannot be `nil` (semantics.md 2.5): E0724 for an
// integer, a string, a record and an enumeration, as for any other value that cannot be converted.

type
  TRec = record
    X: Integer;
  end;
  TColor = (Red, Green);

var
  R: TRec;
begin
  WriteLn(Integer(nil));
  WriteLn(string(nil));
  R := TRec(nil);
  WriteLn(Ord(TColor(nil)));
end.
