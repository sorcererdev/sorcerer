# frozen_string_literal: true

require "booking/models"
require "booking/close_table"

RSpec.describe Booking::CloseTable do
  it "keeps the other tables" do
    kept = described_class.new.close_table([Booking::Reservation.new(1)], 2)
    expect(kept.first.for?(1)).to be(true)
  end
end
