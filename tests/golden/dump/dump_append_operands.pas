program DumpAppendOperands;

// What a global string read before an operand or an index costs (types.md 9.1; M7-147): when that
// cannot run a destructor, no counted copy of S is taken (`AppendStr` and `StrIndex` read a
// `LoadGlobal`). That is so for a variable, a constant, a character made of a number, and a field
// of a reference counted instance in a global or in an array. A local string is not copied either
// when the values after it in an `array of const` are plain. The last two statements before `Q`
// make an instance and could free the one of the last time round a loop: S is copied
// (`LoadGlobalRef`). An array of instances is not copied (`RefFieldGet`) to read the element at a
// field of the same record, or at its length less one.

type
  INamed = interface
    ['{6F1B2C4E-0D3A-4B7F-9C11-223344556677}']
  end;
  TCounted = class(TInterfacedObject, INamed)
    Name: string;
    N: Integer;
  end;
  TQueue = record
    Items: TArray<TCounted>;
    Head: Integer;
    function First: TCounted;
    function Last: TCounted;
  end;

function TQueue.First: TCounted;
begin
  Result := Items[Head];
end;

function TQueue.Last: TCounted;
begin
  Result := Items[Length(Items) - 1];
end;

var
  S, T: string;
  N: Integer;
  C: Char;
  O: TCounted;
  L: TArray<TCounted>;
  Q: TQueue;

procedure Count(const Values: array of const);
begin
  N := N + Length(Values);
end;

procedure Show(const Prefix: string);
begin
  var Text := Prefix + 'z';
  Count([Text, N, T]);
  N := 0;
end;

begin
  O := TCounted.Create;
  L := [O];
  S := S + T;
  S := S + 'x';
  S := S + Chr(65 + N) + ',';
  Show('y');
  S := S + O.Name;
  S := S + L[N].Name;
  C := S[O.N + 1];
  S := S + Chr(65 + Ord((TCounted.Create as INamed) = nil));
  C := S[1 + Ord((TCounted.Create as INamed) = nil)];
  Q.Items := L;
  WriteLn(S, C, Q.First = Q.Last);
end.
