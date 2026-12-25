Feature: Tabs

  Background:
    Given I am on "/popup.html"

  Scenario: A link that opens a tab
    When I click the "Link to counter (new tab)" link
    And I switch to the new tab
    Then the page title should be "Counter"
    And steps in TypeScript are given the page "Counter"
    And there should be 2 tabs
    When I switch to tab 1
    Then the page title should be "Popup test"

  Scenario: Open a tab and close it
    When I open a new tab
    Then there should be 2 tabs
    When I close the tab
    Then there should be 1 tab
    And the page title should be "Popup test"
