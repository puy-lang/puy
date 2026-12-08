program AssignValueMovedToPlace;

// Assigning a value to a captured variable, a `var` or `out` parameter or a global: the temporary that
// holds the value (a new instance, a copy of another variable) is let go of once the place has
// its own reference, so clearing the place frees the instance at once, as it does for a local
// variable, instead of at the end of the routine (docs/design/lifetime.md 3.4).

type
  TItem = class(TRefObject)
    Name: string;
    constructor Create(const AName: string);
    destructor Destroy; override;
  end;

var
  G: TItem;

constructor TItem.Create(const AName: string);
begin
  Name := AName;
end;

destructor TItem.Destroy;
begin
  WriteLn('destroy ', Name);
  inherited;
end;

procedure Captured;
var
  Item: TItem;
  F: TProc;
begin
  Item := TItem.Create('captured');
  F := procedure
    begin
      if Item <> nil then
        WriteLn('item ', Item.Name);
    end;
  F();
  F := nil;
  Item := nil;
  WriteLn('captured cleared');
end;

procedure SetParam(var Item: TItem);
begin
  Item := TItem.Create('var param');
  Item := nil;
  WriteLn('var param cleared');
end;

procedure VarParam;
var
  Item: TItem;
begin
  Item := nil;
  SetParam(Item);
  WriteLn('var param returned');
end;

procedure SetOut(out Item: TItem);
begin
  Item := TItem.Create('out param');
  Item := nil;
  WriteLn('out param cleared');
end;

procedure OutParam;
var
  Item: TItem;
begin
  SetOut(Item);
  WriteLn('out param returned');
end;

procedure Global;
begin
  G := TItem.Create('global');
  G := nil;
  WriteLn('global cleared');
end;

procedure CopyToGlobal;
var
  Item: TItem;
  F: TProc;
begin
  Item := TItem.Create('copy');
  F := procedure
    begin
      WriteLn('item ', Item.Name);
    end;
  F := nil;
  G := Item;
  Item := nil;
  G := nil;
  WriteLn('copy cleared');
end;

begin
  Captured;
  VarParam;
  OutParam;
  Global;
  CopyToGlobal;
  WriteLn('end');
end.
