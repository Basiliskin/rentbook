import { expect, test } from "vitest";
import { formatAddress } from "./address";

const FULL = {
  street: "Invented St",
  houseNumber: "12",
  city: "Haifa",
  postalCode: "3303000",
  country: "IL",
};

test("a full address reads street and number, postal code and city, then country", () => {
  expect(formatAddress(FULL)).toBe("Invented St 12, 3303000 Haifa, IL");
});

test("missing house number and postal code leave no gaps or placeholders", () => {
  expect(formatAddress({ ...FULL, houseNumber: null, postalCode: null })).toBe(
    "Invented St, Haifa, IL",
  );
  expect(formatAddress({ ...FULL, houseNumber: " ", postalCode: "" })).toBe(
    "Invented St, Haifa, IL",
  );
});

test("an address awaiting review with no city or country is the street alone", () => {
  expect(
    formatAddress({ street: "7 Invented Lane", houseNumber: null, city: "", postalCode: null, country: "" }),
  ).toBe("7 Invented Lane");
});

test("an empty address formats as empty text", () => {
  expect(
    formatAddress({ street: "", houseNumber: null, city: "", postalCode: null, country: "" }),
  ).toBe("");
});
