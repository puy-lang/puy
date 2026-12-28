program RefcountFreeNil;

uses System.SysUtils, System.Classes, System.Generics.Collections;

// Where removing a `Free` would let go of the object later, lose a comment or leave no
// statement, `puy fix` writes `X := nil`, which lets go of it at the same point (objects.md 3.2).

type
  TOwner = class
  private
    FStream: TMemoryStream;
    FItems: array[0..1] of TMemoryStream;
  public
    destructor Destroy; override;
  end;

  TParent = class(TRefObject)
  public
    Name: string;
  end;

  TChild = class(TRefObject)
  public
    [weak] Parent: TParent;
    destructor Destroy; override;
  end;

destructor TChild.Destroy;
begin
  WriteLn('child of "', Parent.Name, '"');
  inherited;
end;

destructor TOwner.Destroy;
begin
  FItems[0] := nil;
  FStream := nil;
  inherited;
end;

// Statements after it: in the list, in an enclosing `finally`, in an enclosing `except`.
procedure After;
var
  F, G: TMemoryStream;
begin
  F := TMemoryStream.Create;
  try
    WriteLn(F.Size);
  finally
    F := nil;
  end;
  WriteLn('after');
  try
    G := TMemoryStream.Create;
    try
      WriteLn(G.Size);
    finally
      G := nil;
    end;
  finally
    WriteLn('outer');
  end;
end;

procedure Handled;
begin
  try
    var F := TMemoryStream.Create;
    try
      WriteLn(F.Size);
    finally
      F := nil;
    end;
  except
    WriteLn('failed');
  end;
end;

procedure InLoop;
begin
  for var I := 1 to 2 do
  begin
    var F := TMemoryStream.Create;
    try
      WriteLn(F.Size);
    finally
      F := nil;
    end;
  end;
end;

// The only statement of a branch or a block.
procedure Branch(S, T, U: TMemoryStream);
begin
  if S <> nil then
    S := nil
  else if T <> nil then
  begin
    T := nil;
  end
  else
    try
      WriteLn('body');
    finally
      U := nil;
    end;
end;

// A comment or a directive would be lost, or left without its statement.
procedure Comments;
var
  F, G, H: TMemoryStream;
begin
  F := TMemoryStream.Create;
  G := TMemoryStream.Create;
  H := TMemoryStream.Create;
  try
    WriteLn(F.Size, G.Size, H.Size);
  finally
    // close them
    F := nil;
    G := nil; // the second
    {$IFDEF PUY} H := nil; {$ENDIF}
  end;
end;

// Without the `Free`, `Kept` would be let go of first, and the destructor of `Child` would read it.
procedure Weak;
var
  Kept: TParent;
  Child: TChild;
begin
  Kept := TParent.Create;
  Child := TChild.Create;
  Child.Parent := Kept;
  try
    WriteLn('weak');
  finally
    Child := nil;
  end;
end;

// Not a variable the routine lets go of: `Result`, `var` parameters, captured variables.
function Made: TMemoryStream;
begin
  Result := TMemoryStream.Create;
  Result := nil;
end;

procedure Shared(var S: TMemoryStream);
begin
  WriteLn(S.Size);
  S := nil;
end;

function Captured: TFunc<Int64>;
begin
  var S := TMemoryStream.Create;
  Result := function: Int64
    begin
      Result := S.Size;
    end;
  S := nil;
end;

// `FreeAndNil` is always `nil`.
procedure AndNil;
var
  F: TMemoryStream;
begin
  F := TMemoryStream.Create;
  try
    WriteLn(F.Size);
  finally
    F := nil;
  end;
end;

var
  M: TMemoryStream;
begin
  After;
  Handled;
  InLoop;
  Branch(nil, nil, TMemoryStream.Create);
  Comments;
  Weak;
  Made;
  M := TMemoryStream.Create;
  Shared(M);
  WriteLn(M = nil);
  AndNil;
  var O := TOwner.Create;
  O.Free;
  // A global variable is let go of only after the program has ended
  try
    M := TMemoryStream.Create;
  finally
    M := nil;
  end;
end.
