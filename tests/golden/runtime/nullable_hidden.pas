program NullableHidden;

// A Nullable<T> the program declares hides System's; System.Nullable<T> still names System's.

type
  Nullable<T> = record
    Item: T;
    Present: Boolean;
  end;

begin
  var Mine: Nullable<Integer> := Default(Nullable<Integer>);
  Mine.Item := 5;
  WriteLn(Mine.Item, ' ', Mine.Present);
  var Theirs: System.Nullable<Integer> := 6;
  WriteLn(Theirs.HasValue, ' ', Theirs.Value);
end.
