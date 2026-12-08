program RefcountLendRoot;

// A field of an instance of a reference counted class passed to a `var` parameter keeps the
// instance alive for the call (the loan counts it; objects.md 14.3): the call can let go of
// the last other reference, and the value is written back before the instance is destroyed.
// The same holds for a record field lent where it is (a flat place).

type
  TItem = record
    Name: string;
    N: Integer;
  end;

  TBox = class(TRefObject)
  public
    Text: string;
    Item: TItem;
    destructor Destroy; override;
  end;

var
  Current: TBox;

destructor TBox.Destroy;
begin
  WriteLn('destroy with ', Text, ', ', Item.Name, ' ', Item.N);
  inherited Destroy;
end;

procedure Change(var S: string);
begin
  Current := nil;
  S := S + ' changed';
  WriteLn('in the call');
end;

procedure ChangeItem(var R: TItem);
begin
  Current := nil;
  R.Name := R.Name + ' changed';
  R.N := R.N + 1;
  WriteLn('in the call of the record');
end;

procedure Run;
begin
  Current := TBox.Create;
  Current.Text := 'text';
  Change(Current.Text);
  WriteLn('after the call: ', Assigned(Current));
  Current := TBox.Create;
  Current.Text := 'box';
  Current.Item.Name := 'item';
  ChangeItem(Current.Item);
  WriteLn('after the call of the record: ', Assigned(Current));
end;

begin
  Run;
  WriteLn('end');
end.
