program CommentAfterOperator;
begin
  // A comment on the line of the operator goes with the operand when the line breaks
  V := A +
      { c } Foo(
        1
      );
  Total := FirstMeasuredValue + SecondMeasuredValue + ThirdMeasuredValue +
      { scaled } FourthMeasuredValue * Factor;
  // Written at the start of the operand's line, it stays there
  V := A +
      { c } Foo(1);
  V := A +
      { a } { b } B;
  // A comment on a line of its own keeps its line
  V := A +
      { c }
      Foo(1);
  V := A +
      { alone }
      { c } B;
  // A blank line between two comments is kept, one after the operator is not
  V := A +
      { alone }

      { c } B;
  // One at the end of the operator's line stays there
  V := A + { first }
      { c } B;
  V := A + // first
      { c } B;
  // A line break before the operator moves after it, and the comment stays with the operand
  V := A +
      { c } B;
  // Without a line break the comment stays on the line
  V := A + { c } B;
  // At the start of a statement a comment goes on its own line
  { d }
  V := 1;
end.
