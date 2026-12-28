program LendObjectFieldWhole;

// Reading or writing whole a record field of an instance while it, or one of its fields, is lent
// to a `var` parameter (semantics.md 7.1): a read is refused as a copy, a write as an access to
// the field, whichever of the slots is lent. An element of a static array field may be used while
// another one is lent.

uses
  System.SysUtils;

type
  TPoint = record
    X, Y: Integer;
  end;

  TNode = class
    P: TPoint;
    A: array[0..2] of Integer;
  end;

var
  Node, Other: TNode;

procedure Show(const P: TPoint);
begin
  WriteLn('not here ', P.X);
end;

procedure Touch(const What: string);
begin
  try
    Show(Node.P);
  except
    on E: EAliasError do
      WriteLn(What, ', read: ', E.Message);
  end;
  try
    Other.P := Node.P;
  except
    on E: EAliasError do
      WriteLn(What, ', copy: ', E.Message);
  end;
  try
    Node.P := Default(TPoint);
  except
    on E: EAliasError do
      WriteLn(What, ', write: ', E.Message);
  end;
end;

procedure LendWhole(var P: TPoint);
begin
  P.X := 1;
  Touch('whole');
end;

procedure LendField(var V: Integer; const What: string);
begin
  V := 2;
  Touch(What);
end;

procedure LendElement(var V: Integer; I: Integer);
begin
  V := 3;
  Node.A[I] := 4;
  WriteLn('element: ', Node.A[I]);
end;

begin
  Node := TNode.Create;
  Other := TNode.Create;
  LendWhole(Node.P);
  LendField(Node.P.X, 'first');
  LendField(Node.P.Y, 'second');
  LendElement(Node.A[0], 1);
  Other.Free;
  Node.Free;
end.
