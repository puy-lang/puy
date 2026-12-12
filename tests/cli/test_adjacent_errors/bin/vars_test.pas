unit vars_test;

// E0700: `Count` is a variable of the program

interface

implementation

uses vars;

[Test]
procedure ReadsCount;
begin
  Assert(Count = 1);
end;

end.
