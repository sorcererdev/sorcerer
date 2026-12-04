test_that("close_table keeps the other tables", {
  kept <- close_table(list(new_booking(1)), 2)
  expect_equal(kept[[1]]$table, 1)
})
