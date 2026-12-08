program AppendClassFieldHandle;

// Appending to a field of an instance whose only reference is the variable an operand replaces
// (types.md 9.1, objects.md 2.2): the handle is copied and counted before the operands run, so
// the first instance lives until the append has written to it (it is destroyed with the appended
// text when the main block lets the copy go); the write does not go to the instance put in the
// variable. Borrowing the handle would write to the freed instance (EAccessViolation).

type
  TNode = class(TRefObject)
    S: string;
    destructor Destroy; override;
  end;

var
  O: TNode;

destructor TNode.Destroy;
begin
  WriteLn('destroy ', S);
  inherited;
end;

function Swap: string;
begin
  O := TNode.Create;
  O.S := 'other';
  WriteLn('swapped');
  Result := '!';
end;

procedure Init;
begin
  O := TNode.Create;
  O.S := 'a';
end;

begin
  Init;
  O.S := O.S + Swap;
  WriteLn(O.S);
  O := nil;
  WriteLn('end');
end.
