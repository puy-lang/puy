program DumpResultFieldUnique;

// Writes of a record variable's fields in a row (`Result.A := ...; Result.B := ...`) make it
// unique once (optimization rule 16, docs/design/vm.md 3.15; M5-286): the `Unique` of each later
// write goes while nothing in between may share the block. A call, a copy of the variable, or a
// `var` argument of it keeps the next `Unique`, and the copy keeps its own value.

type
  TRec = record
    Name: string;
    A, B: Integer;
    X: Double;
  end;

var
  Saved: TRec;

function Touch(const R: TRec): Integer;
begin
  Result := R.A;
end;

procedure Bump(var R: TRec);
begin
  R.A := R.A + 100;
end;

// One Unique: every write is of a field, with values that cannot hold the block
function Make(const S: string; N: Integer): TRec;
begin
  Result := Default(TRec);
  Result.Name := S;
  Result.A := N;
  Result.B := Result.A + 1;
  Result.X := N / 2;
end;

// A call between the writes keeps the Unique after it
function AfterCall(N: Integer): TRec;
begin
  Result := Default(TRec);
  Result.A := N;
  Result.B := Touch(Result);
  Result.X := 1.5;
end;

// A copy between the writes keeps the Unique after it, and the copy keeps its value
function AfterCopy(N: Integer): TRec;
begin
  Result := Default(TRec);
  Result.A := N;
  Saved := Result;
  Result.A := N + 1;
  Result.B := N + 2;
end;

// A variable passed by `var` keeps every Unique
procedure ByVar;
var
  R: TRec;
begin
  R := Default(TRec);
  R.A := 1;
  Bump(R);
  R.B := 2;
  WriteLn(R.A, ' ', R.B);
end;

var
  R: TRec;
begin
  R := Make('m', 4);
  WriteLn(R.Name, ' ', R.A, ' ', R.B, ' ', R.X:0:1);
  R := AfterCall(7);
  WriteLn(R.A, ' ', R.B, ' ', R.X:0:1);
  R := AfterCopy(1);
  WriteLn(Saved.A, ' ', Saved.B, ' ', R.A, ' ', R.B);
  ByVar;
end.
