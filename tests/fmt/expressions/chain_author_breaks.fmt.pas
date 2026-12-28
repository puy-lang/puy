program ChainAuthorBreaks;
begin
  // A line break before a `.` breaks the chain before every `.` after the first call
  Edit(FName)
      .Caption('Name')
      .Required
      .Name('Name');
  // Also before a single one
  Foo(1)
      .Bar(2);
  // One before the first call breaks the chain from there on
  Query
      .Where(1)
      .Limit(2);
  System.SysUtils
      .TFoo
      .Create(1);
  Line := Reader
      .ReadLine;
  // After an operator the operand starts on a line of its own, but not the first operand
  Total := 1 +
      Foo(1)
          .Bar;
  Total := Foo(1)
      .Bar + 2 * 3;
  // Both the list of the first call and the chain
  Foo(
    First,
    Second
  )
      .Bar(1)
      .Baz(2);
  // A label of a `case`
  case Kind of
    TKinds
        .First: Run;
  end;
  // A line break after a `.` or before a bracket is dropped
  Foo(1).Bar(2).Baz(3);
  // Comments before a `.` keep their places
  Child(Name) // the program
      // its input
      .Stdin(TStdio.Null)
      .Spawn; // go
  // A comment before a `.` breaks the line there, also one within the line
  Foo(1) { one }
      .Bar(2)
      .Baz(3);
end.
