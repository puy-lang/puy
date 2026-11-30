program AnonStaticCall;

// A static method called without `Self.` in an anonymous method needs no `Self`: the anonymous
// method does not capture it (isolates.md 2.5), and the call works the same in a record, a class
// and an instantiation of a generic class.

type
  TRec = record
    N: Integer;
    class function Twice(X: Integer): Integer; static;
    function Run: Integer;
  end;

  TBox = class
    Name: string;
    class function Tag: string; static;
    function Run: string;
  end;

  TGen<T> = class
    class function Size: Integer; static;
    function Run: Integer;
  end;

class function TRec.Twice(X: Integer): Integer;
begin
  Result := X * 2;
end;

function TRec.Run: Integer;
var
  F: TFunc<Integer>;
begin
  F := function: Integer begin Result := Twice(21) end;
  Result := F();
end;

class function TBox.Tag: string;
begin
  Result := 'box';
end;

function TBox.Run: string;
var
  F: TFunc<string>;
begin
  F := function: string begin Result := Tag + ':' + Name end;
  Result := F();
end;

class function TGen<T>.Size: Integer;
begin
  Result := 8;
end;

function TGen<T>.Run: Integer;
var
  F: TFunc<Integer>;
begin
  F := function: Integer begin Result := Size end;
  Result := F();
end;

var
  R: TRec;
  B: TBox;
  G: TGen<Int64>;

begin
  R.N := 0;
  WriteLn(R.Run);
  B := TBox.Create;
  B.Name := 'b';
  WriteLn(B.Run);
  B.Free;
  G := TGen<Int64>.Create;
  WriteLn(G.Run);
  G.Free;
end.
