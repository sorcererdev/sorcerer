# frozen_string_literal: true

module Booking
  # Audit.
  module Audit
    def self.todo_helper(value)
      limit = nil # hole limit: the largest value allowed
      raise NotImplementedError, "hole body: what the helper does with value under limit"
    end
  end
end
