Feature: Remembered values

  Scenario: The text of an element
    Given I am on "/example-domain.html"
    When I remember the heading as "title"
    Then the page title should be "$title"

  Scenario: A value in a name, a table and a text
    Given I remember "Salama Ashoush" as "name"
    And I am on "/forms.html"
    When I fill in the form:
      | Full Name | $name |
    Then the "Full Name" field should have the value "$name"
    When I fill the "Bio" field with:
      """
      $name costs $$5
      """
    Then the "Bio" field should have the value "Salama Ashoush costs $$5"
