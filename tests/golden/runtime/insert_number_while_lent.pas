program InsertNumberWhileLent;

// While a field of a record is lent to a `var` parameter, Insert and A := A + [X] refuse to copy
// that record into an array (types.md chapter 3), whether it takes one slot or more. A number, or
// a record that holds only one, is never taken for the lent record, whatever its value.

uses System.SysUtils;

type
  TNum = record
    X: Integer;
  end;
  TPair = record
    X, Y: Integer;
  end;
  // Not laid out flat: the only slot of TWrap refers to the lent record
  TBig = record
    Items: array[0..99] of Integer;
    X: Integer;
  end;
  TWrap = record
    Big: TBig;
  end;

var
  Num: TNum;
  Pair: TPair;
  Wrap: TWrap;
  Nums: TArray<TNum>;
  Pairs: TArray<TPair>;
  Wraps: TArray<TWrap>;
  Ints: TArray<Integer>;

procedure Refused(var X: Integer; Which: Integer);
begin
  try
    case Which of
      0: Insert(Num, Nums, 0);
      1: Nums := Nums + [Num];
      2: Insert(Pair, Pairs, 0);
      3: Pairs := Pairs + [Pair];
      4: Insert(Wrap, Wraps, 0);
      5: Wraps := Wraps + [Wrap];
    end;
    WriteLn('not reached');
  except
    on E: EAliasError do
      WriteLn(Which, ': ', E.Message);
  end;
end;

procedure Numbers(var X: Integer);
var
  Q: TNum;
begin
  Q := Default(TNum);
  for var I := 1 to 200 do
  begin
    Q.X := I;
    Insert(I, Ints, 0);
    Ints := Ints + [I];
    Insert(Q, Nums, 0);
    Nums := Nums + [Q];
  end;
end;

begin
  Refused(Num.X, 0);
  Refused(Num.X, 1);
  Refused(Pair.X, 2);
  Refused(Pair.X, 3);
  Refused(Wrap.Big.X, 4);
  Refused(Wrap.Big.X, 5);
  Numbers(Pair.X);
  WriteLn(Length(Ints), ' ', Ints[0], ' ', Length(Nums), ' ', Nums[0].X, ' ', Nums[399].X);
end.
