Feature: Tables

  Background:
    Given I am on "/orders.html"

  Scenario: Compare the columns that matter
    Then the "Orders" table should have these rows:
      | Item   | Count |
      | Tea    | 2     |
      | Coffee | 1     |
    And the "Orders" table should include these rows:
      | Price | Item   |
      | 4.50  | Coffee |

  Scenario: Use a row by what is in it
    When I click the "Cancel" button in the "Tea" row
    Then I should not see the "Tea" row
    And I should see 1 "Cancel" button in the "Orders" table

  Scenario: How it looks and how it is read out
    Then the text "Coffee is late" should have the style "color" of "rgb(200, 0, 0)"
    And the main content should have this structure:
      """
      - heading "Orders" [level=1]
      - link "Download as CSV"
      """
    And the "Details" button should be collapsed
    When I click the "Details" button
    Then the "Details" button should be expanded

  Scenario: Download
    When I download a file with the "Download as CSV" link
    Then the downloaded file should be called "orders.csv"
    And the downloaded file should contain "Tea,2"
