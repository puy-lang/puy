program BinaryWrap;
begin
  // A chain breaks after an operator where the rest does not fit, the continuation two levels in
  if (RequestCount > RequestLimit) and not CancellationRequested and
      (RetryCount < MaximumRetryCount) then
    Stop;
  Total := FirstMeasuredValue + SecondMeasuredValue + ThirdMeasuredValue + FourthMeasuredValue +
      Fifth;
  // The chain of the lowest precedence breaks first; an operand of a higher one stays whole
  Ready := (FirstMeasuredValue + SecondMeasuredValue) * ScaleFactor >
      LowerBound + ThresholdValue and Enabled;
  // Inside brackets the continuation is still two levels from the statement
  if Enabled and
      (FirstConditionHolds or SecondConditionHolds or ThirdConditionHolds or FourthHolds) then
    Stop;
  // A short expression stays on its line
  Small := A + B * C and not D;
end.
